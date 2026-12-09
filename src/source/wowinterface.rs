//! WoWInterface (MMOUI): many files' details in one request.

use serde::Deserialize;

use super::{Check, Found, Latest, SourceKind, http};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct File {
    id: u32,
    version: String,
    file_name: String,
    download_uri: String,
    #[serde(default)]
    change_log: String,
}

/// The newest file of each of `ids`, in order.
pub(crate) fn latest(ids: &[u32]) -> Vec<Found> {
    let joined: Vec<String> = ids.iter().map(u32::to_string).collect();
    let url = format!(
        "https://api.mmoui.com/v4/game/WOW/filedetails/{}.json",
        joined.join(",")
    );
    match http::get::<Vec<File>>(&url, &[]) {
        Ok(files) => ids.iter().map(|&id| pick(&files, id)).collect(),
        Err(failure) => ids
            .iter()
            .map(|_| Err(Check::Failed(failure.said.clone())))
            .collect(),
    }
}

fn pick(files: &[File], id: u32) -> Found {
    let file = files
        .iter()
        .find(|file| file.id == id)
        .ok_or_else(|| Check::Unavailable("Not on WoWInterface.".to_owned()))?;
    Ok(Latest {
        source: SourceKind::WowInterface,
        version: file.version.clone(),
        file_id: None,
        file_name: file.file_name.clone(),
        download_url: Some(file.download_uri.clone()),
        page_url: Some(format!("https://www.wowinterface.com/downloads/info{id}")),
        changelog: (!file.change_log.trim().is_empty()).then(|| file.change_log.clone()),
        requires: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILES: &str = r#"[
        {"id":25159,"categoryId":160,"version":"v2.8.4","lastUpdate":1796578668000,
         "checksum":"cbde53b7bceca8fea334b13e70e73692","fileName":"AuctionDB-v2.8.4.zip",
         "downloadUri":"https://cdn.wowinterface.com/downloads/getfile.php?id=25159&d=1796578668&minion",
         "pendingUpdate":0,"title":"Auction House DataBase (AHDB) Classic","author":"MooreaTv"}
    ]"#;

    #[test]
    fn each_file_is_found_by_its_id() {
        let files: Vec<File> = serde_json::from_str(FILES).unwrap();
        let found = pick(&files, 25159).unwrap();
        assert_eq!(found.version, "v2.8.4");
        assert_eq!(found.file_name, "AuctionDB-v2.8.4.zip");
        assert_eq!(
            found.page_url.as_deref(),
            Some("https://www.wowinterface.com/downloads/info25159")
        );
        assert_eq!(
            pick(&files, 1),
            Err(Check::Unavailable("Not on WoWInterface.".to_owned()))
        );
    }
}
