use super::*;

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub(super) struct ProviderProfile {
    pub id: u64,
    pub service: Service,
    pub endpoint: String,
    #[serde(default)]
    pub endpoints: Vec<String>,
    pub model: String,
    pub models: Vec<String>,
}
impl App {
    pub(super) fn load_profiles(&mut self) -> qyroq_core::Result<()> {
        let saved = self.store.setting("native:profiles", "")?;
        if saved.is_empty() {
            for service in Service::ALL {
                let current = service == self.service;
                let model = if current {
                    self.model.clone()
                } else {
                    self.store
                        .setting(&format!("native:{}:model", service.key()), "")?
                };
                let endpoint = if current {
                    self.endpoint.clone()
                } else {
                    self.store.setting(
                        &format!("native:{}:endpoint", service.key()),
                        service.endpoint(),
                    )?
                };
                if model.is_empty() || endpoint.is_empty() {
                    continue;
                }
                let mut models: Vec<String> = serde_json::from_str(
                    &self
                        .store
                        .setting(&format!("native:{}:models", service.key()), "[]")?,
                )
                .unwrap_or_default();
                if !models.contains(&model) {
                    models.push(model.clone());
                }
                self.profiles.push(ProviderProfile {
                    id: self.profiles.len() as u64 + 1,
                    service,
                    endpoint: endpoint.clone(),
                    endpoints: vec![endpoint],
                    model,
                    models,
                });
            }
            self.store
                .set_setting("native:profiles", &serde_json::to_string(&self.profiles)?)?;
        } else {
            self.profiles = serde_json::from_str(&saved)?;
        }
        // Migrate profiles that stored a single endpoint.
        for profile in &mut self.profiles {
            if profile.endpoints.is_empty() {
                profile.endpoints = vec![profile.endpoint.clone()];
            } else if profile.endpoint.trim().is_empty() {
                profile.endpoint = profile.endpoints[0].clone();
            }
        }
        let active = self
            .store
            .setting("native:profile", "")?
            .parse::<u64>()
            .ok();
        let profile = active
            .and_then(|id| self.profiles.iter().find(|p| p.id == id))
            .or_else(|| {
                self.profiles
                    .iter()
                    .find(|p| p.service == self.service && p.endpoint == self.endpoint)
            });
        if let Some(profile) = profile.cloned() {
            self.select_profile(&profile);
        }
        Ok(())
    }
    #[cfg(test)]
    pub(super) fn fresh_provider_draft(&mut self) {
        self.profile_id = None;
        self.service = Service::OpenAi;
        self.endpoint = self.service.endpoint().into();
        self.endpoints = vec![self.endpoint.clone()];
        self.model.clear();
        self.model_names.clear();
        self.models = combo_box::State::new(vec![]);
        self.key.clear();
        self.peek = false;
        self.testing = false;
        self.connected = None;
        self.request_id += 1;
    }
    pub(super) fn select_profile(&mut self, profile: &ProviderProfile) {
        if self.profile_id != Some(profile.id) || self.endpoint != profile.endpoint {
            self.connected = None;
        }
        self.profile_id = Some(profile.id);
        self.service = profile.service;
        self.endpoints = if profile.endpoints.is_empty() {
            vec![profile.endpoint.clone()]
        } else {
            profile.endpoints.clone()
        };
        self.endpoint = self.endpoints[0].clone();
        self.model = profile.model.clone();
        self.model_names = profile.models.clone();
        self.models = combo_box::State::new(self.model_names.clone());
        self.key.clear();
        self.peek = false;
        self.testing = false;
        self.request_id += 1;
    }
    pub(super) fn save_profile(&mut self) -> qyroq_core::Result<()> {
        if !self.model_names.contains(&self.model) {
            self.model_names.push(self.model.clone());
        }
        let mut endpoints: Vec<String> = self
            .endpoints
            .iter()
            .map(|e| e.trim().to_owned())
            .filter(|e| !e.is_empty())
            .collect();
        if endpoints.is_empty() {
            endpoints = vec![self.endpoint.trim().to_owned()];
        }
        let endpoint = endpoints[0].clone();
        let id = self
            .profile_id
            .unwrap_or_else(|| self.profiles.iter().map(|p| p.id).max().unwrap_or(0) + 1);
        let profile = ProviderProfile {
            id,
            service: self.service,
            endpoint,
            endpoints,
            model: self.model.trim().into(),
            models: self.model_names.clone(),
        };
        let mut profiles = self.profiles.clone();
        if let Some(existing) = profiles.iter_mut().find(|p| p.id == id) {
            *existing = profile;
        } else {
            profiles.push(profile);
        }
        self.store
            .set_setting("native:profiles", &serde_json::to_string(&profiles)?)?;
        self.store.set_setting("native:profile", &id.to_string())?;
        self.profiles = profiles;
        self.profile_id = Some(id);
        self.refresh_choices()?;
        Ok(())
    }
    pub(super) fn delete_profile(&mut self, id: u64) -> qyroq_core::Result<()> {
        self.profiles.retain(|p| p.id != id);
        self.store
            .set_setting("native:profiles", &serde_json::to_string(&self.profiles)?)?;
        if self.profile_id == Some(id) {
            self.profile_id = None;
            if let Some(next) = self.profiles.first().cloned() {
                self.select_profile(&next);
                self.store
                    .set_setting("native:profile", &next.id.to_string())?;
            } else {
                self.store.set_setting("native:profile", "")?;
            }
        }
        self.refresh_choices()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn model_menu_groups_duplicate_routes_and_preserves_agent_profiles() {
        let root = std::env::temp_dir().join(format!("qyroq-model-menu-{}", std::process::id()));
        let database = root.join("state.db");
        let store = Store::open(&database).unwrap();
        let session = store.create_session().unwrap();
        store.set_session_profile(session, Some(9)).unwrap();
        let saved = serde_json::json!([
            {"id":4,"service":"Subq","endpoint":"https://api.subq.ai/v1","models":["shared","shared","first-only"],"model":"shared"},
            {"id":9,"service":"Subq","endpoint":"https://api.subq.ai/v1/","models":["shared","second-only"],"model":"shared"},
            {"id":11,"service":"Subq","endpoint":"https://api.subq.ai/v1","endpoints":["https://api.subq.ai/v1","https://other.example/v1"],"models":[],"model":"shared"}
        ]).to_string();
        store.set_setting("native:profiles", &saved).unwrap();
        let mut app = App::new(store, database.clone(), Instant::now()).unwrap();
        let _ = app.update(Message::ModelMenu(true));
        let choices: Vec<_> = app
            .model_choices
            .iter()
            .map(|c| (c.model.as_str(), c.profile))
            .collect();
        assert_eq!(
            choices,
            [
                ("shared", 9),
                ("first-only", 4),
                ("second-only", 9),
                ("shared", 11)
            ]
        );
        assert_eq!(app.store.setting("native:profiles", "").unwrap(), saved);
        let selected = app.model_choices[0].clone();
        let _ = app.update(Message::ChooseModel(selected));
        drop(app);
        let app = App::new(Store::open(&database).unwrap(), database, Instant::now()).unwrap();
        assert_eq!(app.session, session);
        assert_eq!(app.profile_id, Some(9));
        assert_eq!(app.profiles.len(), 3);
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn profiles_with_the_same_service_remain_independent_after_edit_and_restart() {
        let root = std::env::temp_dir().join(format!("qyroq-profiles-{}", std::process::id()));
        let database = root.join("state.db");
        let store = Store::open(&database).unwrap();
        store.set_setting("native:service", "custom").unwrap();
        store
            .set_setting("native:custom:endpoint", "http://127.0.0.1:1234/v1")
            .unwrap();
        store.set_setting("native:custom:model", "first").unwrap();
        let mut app = App::new(store, database.clone(), Instant::now()).unwrap();
        app.route = Route::Providers;
        assert_eq!(app.profiles.len(), 1);
        let first = app.profiles[0].clone();
        app.fresh_provider_draft();
        let _ = app.update(Message::Service(Service::Custom));
        let _ = app.update(Message::EndpointAt(0, "http://127.0.0.1:4321/v1".into()));
        let _ = app.update(Message::Model("second".into()));
        let _ = app.update(Message::Save);
        assert_eq!(app.profiles.len(), 2);
        assert_eq!(app.profiles[0].endpoint, first.endpoint);
        let second = app.profiles[1].clone();
        let _ = app.update(Message::EditProvider(first.id));
        let _ = app.update(Message::Model("first-edited".into()));
        let _ = app.update(Message::Save);
        assert_eq!(app.profiles.len(), 2);
        assert_eq!(app.profiles[1].model, second.model);
        let session = app.session;
        drop(app);
        let restored = App::new(Store::open(&database).unwrap(), database, Instant::now()).unwrap();
        assert_eq!(restored.session, session);
        assert_eq!(restored.profiles.len(), 2);
        assert_eq!(restored.model, "first-edited");
        assert!(
            restored
                .model_choices
                .iter()
                .any(|m| m.profile == second.id && m.model == "second")
        );
        drop(restored);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn provider_with_multiple_endpoints_round_trips_and_deletes() {
        let root = std::env::temp_dir().join(format!("qyroq-endpoints-{}", std::process::id()));
        let database = root.join("state.db");
        let store = Store::open(&database).unwrap();
        let mut app = App::new(store, database.clone(), Instant::now()).unwrap();
        app.route = Route::Providers;
        assert!(app.profiles.is_empty());
        app.fresh_provider_draft();
        assert!(!app.provider_dialog);
        assert_eq!(app.endpoints, vec!["https://api.openai.com/v1".to_string()]);
        app.endpoints.push(String::new());
        assert_eq!(app.endpoints.len(), 2);
        let _ = app.update(Message::EndpointAt(1, "https://api.example.com/v1".into()));
        let _ = app.update(Message::Model("gpt-4o".into()));
        let _ = app.update(Message::Save);
        assert!(!app.provider_dialog);
        assert_eq!(app.profiles.len(), 1);
        assert_eq!(app.profiles[0].endpoints.len(), 2);
        assert_eq!(app.profiles[0].endpoint, "https://api.openai.com/v1");
        assert_eq!(app.endpoints.len(), 2);
        assert_eq!(app.model, "gpt-4o");
        let _ = app.update(Message::RemoveEndpoint(0));
        assert_eq!(app.endpoints.len(), 1);
        assert_eq!(app.endpoint, "https://api.example.com/v1");
        let _ = app.update(Message::RemoveEndpoint(0));
        assert_eq!(app.endpoints.len(), 1);
        assert!(app.endpoints[0].is_empty());
        let id = app.profiles[0].id;
        let _ = app.update(Message::EditProvider(id));
        assert!(app.provider_dialog);
        assert_eq!(app.endpoints.len(), 2);
        assert_eq!(app.endpoint, "https://api.openai.com/v1");
        assert_eq!(app.model, "gpt-4o");
        let _ = app.update(Message::Dismiss);
        assert!(!app.provider_dialog);
        assert_eq!(app.model, "gpt-4o");
        let _ = app.update(Message::Model("gpt-4o-copy".into()));
        let _ = app.update(Message::SaveNew);
        assert_eq!(app.profiles.len(), 2);
        assert_eq!(app.profiles[0].model, "gpt-4o");
        assert_eq!(app.profiles[1].model, "gpt-4o-copy");
        drop(app);
        let mut restored = App::new(
            Store::open(&database).unwrap(),
            database.clone(),
            Instant::now(),
        )
        .unwrap();
        assert_eq!(restored.profiles.len(), 2);
        assert_eq!(restored.profiles[0].endpoints.len(), 2);
        assert_eq!(restored.endpoints.len(), 2);
        let _ = restored.update(Message::DeleteProvider(id));
        assert_eq!(restored.profiles.len(), 1);
        assert_eq!(restored.profiles[0].model, "gpt-4o-copy");
        drop(restored);
        std::fs::remove_dir_all(root).unwrap();
    }
}
