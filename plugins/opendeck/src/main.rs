//! OpenDeck plugin that shows your heart rate on Stream Deck keys.

mod actions;
mod faces;
mod feed;
mod link;
mod motion;
mod paint;
mod render;
mod settings;

use openaction::global_events::{DidReceiveGlobalSettingsEvent, GlobalEventHandler, set_global_event_handler};
use openaction::{OpenActionResult, async_trait, get_global_settings, register_action, run};

use actions::{HeartRate, WebWidget};

struct Globals;

#[async_trait]
impl GlobalEventHandler for Globals {
    async fn plugin_ready(&self) -> OpenActionResult<()> {
        get_global_settings().await
    }

    async fn did_receive_global_settings(&self, event: DidReceiveGlobalSettingsEvent) -> OpenActionResult<()> {
        settings::set_shared_link(event.payload.settings["link"].as_str().unwrap_or_default());
        Ok(())
    }
}

#[tokio::main]
async fn main() -> OpenActionResult<()> {
    // OpenDeck keeps whatever is printed in its plugin log.
    // Only our own messages: the font loader complains about half the fonts on this planet.
    let config = simplelog::ConfigBuilder::new().add_filter_allow_str("hrm_opendeck").build();
    let _ = simplelog::SimpleLogger::init(simplelog::LevelFilter::Info, config);
    // Needed once per process before the first wss:// connection. Marked as deprecated only for
    // its lack of post-quantum key exchange; the alternative drags in a large C library.
    #[expect(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();

    set_global_event_handler(&Globals);
    register_action(HeartRate).await;
    register_action(WebWidget).await;
    run(std::env::args().collect()).await
}
