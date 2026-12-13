use super::{
    OAuthClient, http_client, load_oauth_client_secret, load_refresh_token, refresh_access_token,
};
use crate::Result;
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::Duration;

const RUN_API: &str = "https://run.googleapis.com/v2";
const LOGS_API: &str = "https://logging.googleapis.com/v2/entries:list";
const JOB_ENV: &str = "QYROQ_CLOUD_RUN_JOB";

#[derive(Deserialize)]
struct Operation {
    name: String,
    #[serde(default)]
    done: bool,
    error: Option<Value>,
    response: Option<Execution>,
}

#[derive(Deserialize)]
struct Execution {
    name: String,
    #[serde(rename = "succeededCount", default)]
    succeeded_count: u32,
}

pub(super) fn configured_job() -> Option<String> {
    std::env::var(JOB_ENV).ok().filter(|v| !v.is_empty())
}

fn resource_id(part: &str) -> bool {
    !part.is_empty()
        && part.len() <= 63
        && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

fn job_project(job: &str) -> Result<&str> {
    match job.split('/').collect::<Vec<_>>().as_slice() {
        ["projects", project, "locations", location, "jobs", name]
            if [project, location, name].iter().all(|id| resource_id(id)) =>
        {
            Ok(project)
        }
        _ => Err("Gunakan format projects/PROJECT/locations/REGION/jobs/JOB".into()),
    }
}

pub(super) async fn run(job: &str, client_id: String, argv: &[String]) -> Result<String> {
    job_project(job)?;
    if argv.is_empty()
        || argv.len() > 64
        || argv
            .iter()
            .any(|arg| arg.len() > 16384 || arg.contains('\0'))
    {
        return Err("Argumen Cloud Run tidak valid".into());
    }
    if client_id.is_empty() {
        return Err("Hubungkan akun Google di menu Hybrid".into());
    }
    let oauth = OAuthClient {
        client_id,
        client_secret: load_oauth_client_secret().await?,
    };
    let token = refresh_access_token(&oauth, &load_refresh_token().await?).await?;
    tokio::time::timeout(
        Duration::from_secs(185),
        run_job(&http_client()?, RUN_API, LOGS_API, job, &token, argv),
    )
    .await?
}

async fn run_job(
    http: &reqwest::Client,
    run_api: &str,
    logs_api: &str,
    job: &str,
    token: &str,
    argv: &[String],
) -> Result<String> {
    let project = job_project(job)?;
    let mut operation: Operation = http
        .post(format!("{run_api}/{job}:run"))
        .bearer_auth(token)
        .json(&json!({"overrides":{"containerOverrides":[{"args":argv}],"taskCount":1,"timeout":"120s"}}))
        .send().await?.error_for_status()?.json().await?;
    let prefix = job
        .rsplit_once("/jobs/")
        .ok_or("Cloud Run Job tidak valid")?
        .0;
    let operation_name = operation.name.clone();
    if !operation_name
        .strip_prefix(&format!("{prefix}/operations/"))
        .is_some_and(resource_id)
    {
        return Err("Nama operasi Cloud Run tidak valid".into());
    }
    while !operation.done {
        tokio::time::sleep(Duration::from_secs(2)).await;
        operation = http
            .get(format!("{run_api}/{operation_name}"))
            .bearer_auth(token)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        if operation.name != operation_name {
            return Err("Identitas operasi Cloud Run berubah".into());
        }
    }
    if operation.error.is_some() {
        return Err(format!("Eksekusi Cloud Run gagal ({operation_name})").into());
    }
    let execution = operation
        .response
        .ok_or("Cloud Run tidak mengembalikan eksekusi")?;
    let job_name = job.rsplit('/').next().unwrap_or_default();
    let execution_id = execution
        .name
        .strip_prefix(&format!("{prefix}/executions/"))
        .filter(|name| resource_id(name) && name.starts_with(&format!("{job_name}-")))
        .ok_or("Nama eksekusi Cloud Run tidak cocok dengan job")?;
    let filter = format!(
        r#"resource.type="cloud_run_job" AND resource.labels.job_name="{job_name}" AND labels."run.googleapis.com/execution_name"="{execution_id}""#
    );
    let mut output = format!(
        "Cloud Run {execution_id} (exit={})",
        if execution.succeeded_count == 1 { 0 } else { 1 }
    );
    let mut entries = Vec::new();
    for delay in [0, 1, 2, 3] {
        tokio::time::sleep(Duration::from_secs(delay)).await;
        let mut response = http.post(logs_api).bearer_auth(token)
            .json(&json!({"resourceNames":[format!("projects/{project}")],"filter":filter,"orderBy":"timestamp asc","pageSize":30}))
            .send().await?.error_for_status()?;
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await? {
            if bytes.len() + chunk.len() > 512 * 1024 {
                return Err("Respons log Cloud Run melebihi 512 KiB".into());
            }
            bytes.extend_from_slice(&chunk);
        }
        let value: Value = serde_json::from_slice(&bytes)?;
        entries = value["entries"].as_array().cloned().unwrap_or_default();
        if !entries.is_empty() {
            break;
        }
    }
    for entry in entries {
        if let Some(line) = entry["textPayload"].as_str() {
            let remaining = (64usize * 1024).saturating_sub(output.len() + 1);
            if remaining == 0 {
                break;
            }
            output.push('\n');
            output.push_str(&line[..line.floor_char_boundary(remaining.min(line.len()))]);
        }
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn job_must_be_a_cloud_run_resource_path() {
        assert_eq!(
            job_project("projects/my-project/locations/us-central1/jobs/qyroq").unwrap(),
            "my-project"
        );
        for invalid in [
            "../jobs/foo",
            "https://evil.example/test",
            "projects/p/locations/l/jobs/j?x=y",
        ] {
            assert!(job_project(invalid).is_err());
        }
    }

    #[tokio::test]
    async fn runs_one_job_and_reads_only_its_execution_logs() {
        use std::io::{BufRead, BufReader, Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let operation = "projects/test/locations/local/operations/op";
            for (path, reply) in [
                (
                    "POST /projects/test/locations/local/jobs/qyroq:run",
                    json!({"name":operation}),
                ),
                (
                    "GET /projects/test/locations/local/operations/op",
                    json!({"name":operation,"done":true,
                    "response":{"name":"projects/test/locations/local/executions/qyroq-abc","succeededCount":1}}),
                ),
                (
                    "POST /logs",
                    json!({"entries":[{"textPayload":"output from this job"}]}),
                ),
            ] {
                let (mut connection, _) = listener.accept().unwrap();
                connection
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut reader = BufReader::new(&mut connection);
                let mut first = String::new();
                reader.read_line(&mut first).unwrap();
                assert!(first.starts_with(path), "{first}");
                let mut content_length = 0;
                loop {
                    let mut header = String::new();
                    reader.read_line(&mut header).unwrap();
                    if header == "\r\n" || header.is_empty() {
                        break;
                    }
                    if let Some(value) = header.to_ascii_lowercase().strip_prefix("content-length:")
                    {
                        content_length = value.trim().parse().unwrap();
                    }
                }
                let mut body = vec![0; content_length];
                reader.read_exact(&mut body).unwrap();
                if path.ends_with(":run") {
                    let value: Value = serde_json::from_slice(&body).unwrap();
                    assert_eq!(
                        value["overrides"]["containerOverrides"][0]["args"],
                        json!(["printf", "arg with spaces"])
                    );
                } else if path.ends_with("/logs") {
                    let value: Value = serde_json::from_slice(&body).unwrap();
                    assert!(
                        value["filter"]
                            .as_str()
                            .unwrap()
                            .contains(r#"labels."run.googleapis.com/execution_name"="qyroq-abc""#)
                    );
                }
                let text = reply.to_string();
                write!(connection, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}", text.len()).unwrap();
            }
        });
        let response = run_job(
            &http_client().unwrap(),
            &base,
            &format!("{base}/logs"),
            "projects/test/locations/local/jobs/qyroq",
            "test-token",
            &["printf".into(), "arg with spaces".into()],
        )
        .await
        .unwrap();
        server.join().unwrap();
        assert_eq!(
            response,
            "Cloud Run qyroq-abc (exit=0)\noutput from this job"
        );
    }
}
