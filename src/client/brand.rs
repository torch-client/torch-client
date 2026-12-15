use azalea::ecs::prelude::*;
use azalea::packet::config::SendConfigPacketEvent;
use azalea::packet::login::InLoginState;
use azalea_buf::AzBuf;
use azalea_protocol::packets::config::s_custom_payload::ServerboundCustomPayload;

pub(crate) struct BrandPlugin;

impl azalea::app::Plugin for BrandPlugin {
    fn build(&self, app: &mut azalea::app::App) {
        app.add_systems(
            azalea::app::Update,
            send_brand.before(azalea::client_information::send_client_information),
        );
    }
}

fn send_brand(mut commands: Commands, mut removed: RemovedComponents<InLoginState>) {
    for entity in removed.read() {
        let mut data = Vec::new();
        let _ = crate::modules::client_spoof::brand().azalea_write(&mut data);
        commands.trigger(SendConfigPacketEvent::new(
            entity,
            ServerboundCustomPayload {
                identifier: "brand".into(),
                data: data.into(),
            },
        ));
    }
}
