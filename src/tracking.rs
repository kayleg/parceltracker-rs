use anyhow::Result;

use crate::api::Client;
use crate::models::{Config, Parcel};
use crate::storage::load_config;

pub async fn fetch_parcel(
    parcel: &mut Parcel,
    http: &reqwest::Client,
    client: &Client,
    config: &Config,
) -> Result<()> {
    let info = match crate::carriers::for_carrier(&parcel.resolved_carrier(), config) {
        Some(provider) => match provider.track(http, &parcel.tracking_number).await {
            Ok(info) => info,
            Err(_) => client.get_tracking_info(parcel).await?,
        },
        None => client.get_tracking_info(parcel).await?,
    };
    parcel.tracking_info = Some(info);
    parcel.last_updated = Some(chrono::Utc::now());
    Ok(())
}

pub async fn fetch_new_parcel(parcel: &mut Parcel) -> Result<()> {
    let config = load_config()?;
    let http = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(30))
        .build()?;
    let client = Client::new().await?;
    // Register before fetching, while still allowing keyless carrier lookups
    // when registration with 17track is unavailable.
    if client.register(std::slice::from_ref(parcel)).await.is_ok() {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
    fetch_parcel(parcel, &http, &client, &config).await
}
