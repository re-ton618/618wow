//! The one HTTP client the sites are asked through.

use std::{
    fs::File,
    io::{self, BufWriter, Write},
    path::Path,
    sync::LazyLock,
    time::Duration,
};

use serde::{Serialize, de::DeserializeOwned};
use ureq::{Agent, ResponseExt};

/// The most a site's answer may take, and a download.
const TIMEOUT: Duration = Duration::from_secs(30);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(300);
/// The most of an answer read: the largest list a site sends is a few MB.
const MOST_JSON: u64 = 32 << 20;
/// A connection's buffers, which it has twice (its socket's and its
/// TLS's) and keeps while it waits for the next request, half a MB of them
/// at the client's own sizes. An answer's headers have to fit in the first,
/// so it is as large as the client lets them be; the second takes what is
/// sent, a small question.
const INPUT_BUFFER: usize = 64 << 10;
const OUTPUT_BUFFER: usize = 16 << 10;

static AGENT: LazyLock<Agent> = LazyLock::new(|| {
    Agent::config_builder()
        .timeout_global(Some(TIMEOUT))
        .input_buffer_size(INPUT_BUFFER)
        .output_buffer_size(OUTPUT_BUFFER)
        .user_agent(concat!("618wow/", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
});

/// Why a request failed: the HTTP status the site answered with, where it
/// answered, and what to say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Failure {
    pub status: Option<u16>,
    pub said: String,
}

impl From<ureq::Error> for Failure {
    fn from(error: ureq::Error) -> Self {
        match error {
            ureq::Error::StatusCode(code) => Self {
                status: Some(code),
                said: format!("HTTP {code}."),
            },
            other => Self {
                status: None,
                said: other.to_string(),
            },
        }
    }
}

/// `GET url` with `headers`, its JSON answer read as `T`.
pub(crate) fn get<T: DeserializeOwned>(url: &str, headers: &[(&str, &str)]) -> Result<T, Failure> {
    let mut request = AGENT.get(url);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let mut response = request.call()?;
    Ok(response
        .body_mut()
        .with_config()
        .limit(MOST_JSON)
        .read_json()?)
}

/// `GET url` with `headers`, its answer as text.
pub(crate) fn text(url: &str, headers: &[(&str, &str)]) -> Result<String, Failure> {
    let mut request = AGENT.get(url);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let mut response = request.call()?;
    Ok(response
        .body_mut()
        .with_config()
        .limit(MOST_JSON)
        .read_to_string()?)
}

/// `GET url`, its redirects followed: its answer as text, and every URL
/// asked on the way, `url` first.
pub(crate) fn followed(url: &str) -> Result<(String, Vec<String>), Failure> {
    let mut response = AGENT
        .get(url)
        .config()
        .save_redirect_history(true)
        .build()
        .call()?;
    let through = response
        .get_redirect_history()
        .unwrap_or_default()
        .iter()
        .map(ToString::to_string)
        .collect();
    let text = response
        .body_mut()
        .with_config()
        .limit(MOST_JSON)
        .read_to_string()?;
    Ok((text, through))
}

/// `POST url` with `headers` and `body` as JSON, its JSON answer read as
/// `T`.
pub(crate) fn post<T: DeserializeOwned>(
    url: &str,
    headers: &[(&str, &str)],
    body: &impl Serialize,
) -> Result<T, Failure> {
    let mut request = AGENT.post(url);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let mut response = request.send_json(body)?;
    Ok(response
        .body_mut()
        .with_config()
        .limit(MOST_JSON)
        .read_json()?)
}

/// Downloads `url` into the file `to`, as it comes: the body is never held
/// whole.
pub(crate) fn download(url: &str, to: &Path) -> Result<(), String> {
    let mut response = AGENT
        .get(url)
        .config()
        .timeout_global(Some(DOWNLOAD_TIMEOUT))
        .build()
        .call()
        .map_err(|error| Failure::from(error).said)?;
    let mut reader = response.body_mut().with_config().limit(u64::MAX).reader();
    let written = File::create(to).and_then(|file| {
        let mut file = BufWriter::new(file);
        io::copy(&mut reader, &mut file)?;
        file.flush()
    });
    written.map_err(|error| format!("The download stopped: {error}."))
}
