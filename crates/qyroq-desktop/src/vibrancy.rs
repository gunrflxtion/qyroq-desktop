pub fn apply(window: &dyn iced::window::Window) -> String {
    #[cfg(target_os = "linux")]
    {
        use iced::window::raw_window_handle::RawWindowHandle;
        use x11rb::{
            connection::Connection,
            protocol::xproto::{AtomEnum, ConnectionExt, PropMode},
            wrapper::ConnectionExt as _,
        };
        let result = (|| -> Result<String, Box<dyn std::error::Error>> {
            let handle = window.window_handle()?.as_raw();
            let id = match handle {
                RawWindowHandle::Xlib(h) => h.window as u32,
                RawWindowHandle::Xcb(h) => h.window.get(),
                RawWindowHandle::Wayland(_) => {
                    return Ok("Wayland compositor blur requested".into());
                }
                _ => return Ok("Transparent native surface".into()),
            };
            let (connection, screen) = x11rb::connect(None)?;
            let atom = connection
                .intern_atom(false, b"_KDE_NET_WM_BLUR_BEHIND_REGION")?
                .reply()?
                .atom;
            connection
                .change_property32(PropMode::REPLACE, id, atom, AtomEnum::CARDINAL, &[])?
                .check()?;
            let manager = connection
                .intern_atom(false, format!("_NET_WM_CM_S{screen}").as_bytes())?
                .reply()?
                .atom;
            let active = connection.get_selection_owner(manager)?.reply()?.owner != 0;
            connection.flush()?;
            Ok(if active {
                "X11 transparency; compositor blur requested (requires compositor support)"
            } else {
                "X11 compositor unavailable; transparency/blur unavailable"
            }
            .into())
        })();
        result.unwrap_or_else(|e| format!("Native compositor: {e}"))
    }
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    {
        use iced::window::raw_window_handle::{HandleError, HasWindowHandle, WindowHandle};
        struct Native<'a>(&'a dyn iced::window::Window);
        impl HasWindowHandle for Native<'_> {
            fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
                self.0.window_handle()
            }
        }
        let native = Native(window);
        #[cfg(target_os = "windows")]
        let result = window_vibrancy::apply_mica(&native, None)
            .or_else(|_| window_vibrancy::apply_acrylic(&native, Some((18, 22, 28, 180))));
        #[cfg(target_os = "macos")]
        let result = window_vibrancy::apply_vibrancy(
            &native,
            window_vibrancy::NSVisualEffectMaterial::UnderWindowBackground,
            None,
            Some(12.),
        );
        match result {
            Ok(()) => "Native OS backdrop enabled".into(),
            Err(e) => format!("Native backdrop: {e}"),
        }
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
    {
        let _ = window;
        "Transparent native surface".into()
    }
}
