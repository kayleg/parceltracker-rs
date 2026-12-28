// Alliance Air Freight & Logistics (shipalliance.com) provider. Alliance
// is an LTL / pallet freight forwarder (used by e.g. Zia Tile) that no
// aggregator covers. Its public WorldTrak portal (a Chuck Schubert &
// Associates "CVPortal" install) renders a shipment summary for a waybill
// (housebill) number with one unauthenticated GET — no session or
// ASP.NET postback needed — so this provider scrapes that page.
//
// The page only exposes summary fields (status, ship date, ETA, proof of
// delivery); its checkpoint notes grid is loaded separately and isn't
// used. Events are therefore synthesized from the summary: "Shipped" at
// the ship date, the current status, and "Delivered" once a POD exists.
//
// Times on the page carry no zone. They are read as the machine's local
// time: the delivery window is booked with the recipient in their local
// time, which is the figure that matters for the ETA.

use anyhow::{anyhow, Result};
use chrono::{DateTime, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc};
use regex::Regex;

use crate::models::{TrackingEvent, TrackingInfo};

pub const PORTAL_BASE: &str = "https://worldtrak.shipalliance.com/CVPortal/shipinquiry";

/// The public shipment page for a waybill number, also used as the
/// parcel's tracking URL.
pub fn ship_info_url(tracking_number: &str) -> String {
    format!(
        "{}/ShipInfo.aspx?TrackType=HousebillNo&TrackNo={}",
        PORTAL_BASE, tracking_number
    )
}

pub struct Alliance;

impl Alliance {
    pub async fn track(
        &self,
        http: &reqwest::Client,
        tracking_number: &str,
    ) -> Result<TrackingInfo> {
        let resp = http
            .get(ship_info_url(tracking_number))
            .header("User-Agent", "Mozilla/5.0 (X11; Linux x86_64) parceltracker")
            .send()
            .await?;
        let status = resp.status();
        if !status.is_success() {
            return Err(anyhow!("Alliance WorldTrak returned {}", status));
        }
        let html = resp.text().await?;
        parse_page(&html)
    }
}

/// Text of the `<span id="{id}">…</span>` label, entity-decoded and
/// whitespace-collapsed; None when absent or empty.
fn label(html: &str, id: &str) -> Option<String> {
    let re = Regex::new(&format!(r#"id="{}"[^>]*>([^<]*)<"#, regex::escape(id))).ok()?;
    let raw = re.captures(html)?.get(1)?.as_str();
    let text = raw
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&#39;", "'")
        .replace("&quot;", "\"")
        .replace("&lt;", "<")
        .replace("&gt;", ">");
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    (!text.is_empty()).then_some(text)
}

/// "12/18/2026 2:00 PM", "12/31/2026 by 5:00 PM" or a bare "12/31/2026",
/// as local time. A bare date is taken as end of day.
fn parse_portal_datetime(s: &str) -> Option<DateTime<Utc>> {
    let re = Regex::new(r"(\d{1,2}/\d{1,2}/\d{4})(?:\D*?(\d{1,2}:\d{2}\s*[AaPp][Mm]))?").ok()?;
    let caps = re.captures(s)?;
    let date = NaiveDate::parse_from_str(caps.get(1)?.as_str(), "%m/%d/%Y").ok()?;
    let time = match caps.get(2) {
        Some(t) => {
            let t = t.as_str().split_whitespace().collect::<String>().to_uppercase();
            NaiveTime::parse_from_str(&t, "%I:%M%p").ok()?
        }
        None => NaiveTime::from_hms_opt(23, 59, 0)?,
    };
    let naive = NaiveDateTime::new(date, time);
    Local
        .from_local_datetime(&naive)
        .earliest()
        .map(|dt| dt.with_timezone(&Utc))
}

/// Map the portal's free-text status onto the shared vocabulary.
fn map_status(status: &str, delivered: bool) -> &'static str {
    let s = status.to_uppercase();
    if delivered || (s.contains("DELIVERED") && !s.contains("UNDELIVER") && !s.contains("NOT DELIVERED")) {
        return "Delivered";
    }
    if s.contains("OUT FOR DELIVERY") {
        return "OutForDelivery";
    }
    if ["EXCEPTION", "DAMAGE", "REFUSED", "RETURN", "ON HOLD", "DELAY", "MISSED", "UNDELIVER"]
        .iter()
        .any(|k| s.contains(k))
    {
        return "Exception";
    }
    if ["BOOKED", "ENTERED", "PENDING", "AWAITING PICK"]
        .iter()
        .any(|k| s.contains(k))
    {
        return "InfoReceived";
    }
    "InTransit"
}

/// "SHIPMENT IN TRANSIT" → "Shipment in transit"
fn sentence_case(s: &str) -> String {
    let lower = s.to_lowercase();
    let mut chars = lower.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => lower,
    }
}

pub fn parse_page(html: &str) -> Result<TrackingInfo> {
    // An unknown number still renders the page, with every field empty.
    if label(html, "lblHousebill").is_none() {
        return Err(anyhow!("Alliance: no shipment found for that waybill number"));
    }

    let status = label(html, "lblStatus").unwrap_or_default();
    let shipped = label(html, "lblShipDt").and_then(|s| parse_portal_datetime(&s));
    let eta = label(html, "lblDelDt").and_then(|s| parse_portal_datetime(&s));
    let pod_date = label(html, "lblPODDate");
    let pod_time = label(html, "lblPODTime").unwrap_or_default();
    let pod = pod_date
        .as_ref()
        .and_then(|d| parse_portal_datetime(&format!("{} {}", d, pod_time)));
    let signed_by = label(html, "lblPODName");
    let delivered = pod_date.is_some();
    let status_code = map_status(&status, delivered);

    let mut events = Vec::new();
    if let Some(date) = shipped {
        events.push(TrackingEvent {
            date,
            description: "Shipped".to_string(),
            location: String::new(),
        });
    }
    if let Some(date) = pod {
        events.push(TrackingEvent {
            date,
            description: match &signed_by {
                Some(name) => format!("Delivered, signed for by {}", name),
                None => "Delivered".to_string(),
            },
            location: String::new(),
        });
    }
    events.sort_by_key(|e| std::cmp::Reverse(e.date));

    // Parcel::status_state() sniffs the text before the code and checks
    // "delivered" first, so a not-yet-delivered status must not say it
    // ("NOT DELIVERED - REFUSED" would read as delivered).
    let status_text = if delivered {
        "Delivered".to_string()
    } else if status.is_empty() {
        "In transit".to_string()
    } else {
        let text = sentence_case(&status);
        let lower = text.to_lowercase();
        if lower.contains("delivered") && !lower.contains("undelivered") {
            "Exception".to_string()
        } else {
            text
        }
    };

    Ok(TrackingInfo {
        status_code: status_code.to_string(),
        status_text: Some(status_text),
        current_location: None,
        estimated_delivery_date: if delivered { None } else { eta },
        events,
        raw_data: Some(serde_json::json!({
            "status": status,
            "ship_date": label(html, "lblShipDt"),
            "delivery_date": label(html, "lblDelDt"),
            "service_level": label(html, "lblSL"),
            "pieces": label(html, "lblPiece"),
            "weight": label(html, "lblActWeight"),
            "pod_name": signed_by,
            "pod_date": pod_date,
            "pod_time": label(html, "lblPODTime"),
        })),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // The fields this parser reads, in the markup the live portal uses
    // (values made up).
    fn page(status: &str, pod_name: &str, pod_date: &str, pod_time: &str) -> String {
        format!(
            r#"<span id="lblTrackNo">123456</span>
            <span id="lblHousebillLabel">Housebill Number:</span>&nbsp;
            <span id="lblHousebill">123456</span>
            <span id="lblShipDt">12/18/2026 2:00 PM</span>
            <span id="lblDelDt">12/31/2026  by 5:00 PM</span>
            <span id="lblSL">35-Deferred</span>
            <span id="lblStatus">{status}</span>
            <span id="lblPODName">{pod_name}</span>
            <span id="lblPODDate">{pod_date}</span><span id="lblPODTime">{pod_time}</span>"#
        )
    }

    fn local(y: i32, m: u32, d: u32, h: u32, min: u32) -> DateTime<Utc> {
        Local
            .with_ymd_and_hms(y, m, d, h, min, 0)
            .unwrap()
            .with_timezone(&Utc)
    }

    #[test]
    fn in_transit_page() {
        let info = parse_page(&page("SHIPMENT IN TRANSIT", "", "", "")).unwrap();
        assert_eq!(info.status_code, "InTransit");
        assert_eq!(info.status_text.as_deref(), Some("Shipment in transit"));
        assert_eq!(info.estimated_delivery_date, Some(local(2026, 12, 31, 17, 0)));
        assert_eq!(info.events.len(), 1);
        assert_eq!(info.events[0].description, "Shipped");
        assert_eq!(info.events[0].date, local(2026, 12, 18, 14, 0));
    }

    #[test]
    fn delivered_when_pod_present() {
        let info = parse_page(&page("SHIPMENT IN TRANSIT", "J SMITH", "12/30/2026", "10:15 AM")).unwrap();
        assert_eq!(info.status_code, "Delivered");
        assert_eq!(info.estimated_delivery_date, None);
        assert_eq!(info.events[0].description, "Delivered, signed for by J SMITH");
        assert_eq!(info.events[0].date, local(2026, 12, 30, 10, 15));
        assert_eq!(info.events[1].description, "Shipped");
    }

    #[test]
    fn unknown_waybill_is_an_error() {
        // Live shape for a bogus number: labels present but empty.
        let html = r#"<span id="lblTrackNo">999999999</span>
            <span id="lblHousebillLabel"></span>&nbsp;
            <span id="lblHousebill"></span>
            <span id="lblStatus"></span>"#;
        assert!(parse_page(html).unwrap_err().to_string().contains("no shipment"));
    }

    #[test]
    fn refused_does_not_read_as_delivered() {
        let info = parse_page(&page("NOT DELIVERED - REFUSED", "", "", "")).unwrap();
        assert_eq!(info.status_code, "Exception");
        assert!(!info.status_text.unwrap().to_lowercase().contains("delivered"));
    }

    #[test]
    fn status_vocabulary() {
        assert_eq!(map_status("OUT FOR DELIVERY", false), "OutForDelivery");
        assert_eq!(map_status("DELIVERED", false), "Delivered");
        assert_eq!(map_status("NOT DELIVERED - REFUSED", false), "Exception");
        assert_eq!(map_status("BOOKED", false), "InfoReceived");
        assert_eq!(map_status("ARRIVED AT DESTINATION TERMINAL", false), "InTransit");
    }

    #[test]
    fn bare_date_is_end_of_day() {
        assert_eq!(parse_portal_datetime("12/31/2026"), Some(local(2026, 12, 31, 23, 59)));
        assert_eq!(parse_portal_datetime("tomorrow"), None);
    }
}
