//! Just enough of the obs-websocket 5 protocol to switch scenes and show or hide sources.

use std::time::Duration;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

use crate::rules::ObsCommand;

pub const DEFAULT_ADDRESS: &str = "localhost:4455";
const TIMEOUT: Duration = Duration::from_secs(5);
const WRONG_PASSWORD: u16 = 4009;

#[derive(Clone, Debug)]
pub struct Obs {
    pub address: String,
    pub password: String,
}

impl Default for Obs {
    fn default() -> Self {
        Self { address: DEFAULT_ADDRESS.into(), password: String::new() }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Scene {
    pub name: String,
    pub sources: Vec<String>,
}

pub struct Connection {
    socket: WebSocketStream<MaybeTlsStream<TcpStream>>,
}

type ObsResult<T> = Result<T, String>;

impl Obs {
    /// Whether this can be the address of OBS: a host and a port, nothing else.
    pub fn is_address(address: &str) -> bool {
        format!("ws://{address}").parse::<axum::http::Uri>().is_ok_and(|uri| {
            uri.port_u16().is_some() && uri.path() == "/" && uri.query().is_none() && !address.contains(['/', '@'])
        })
    }

    pub async fn connect(&self) -> ObsResult<Connection> {
        let unreachable =
            || format!("OBS does not answer at {}. Is it open, with its WebSocket server turned on?", self.address);
        let attempt = tokio::time::timeout(TIMEOUT, connect_async(format!("ws://{}", self.address))).await;
        let (socket, _) = attempt.map_err(|_| unreachable())?.map_err(|_| unreachable())?;
        let mut connection = Connection { socket };

        let hello = connection.next(0).await?;
        let mut identify = json!({ "rpcVersion": 1, "eventSubscriptions": 0 });
        if let Some(challenge) = hello.get("authentication") {
            if self.password.is_empty() {
                return Err("OBS asks for a password. Enter the one from its WebSocket settings.".into());
            }
            let part = |name: &str| challenge[name].as_str().unwrap_or_default();
            identify["authentication"] = answer(&self.password, part("salt"), part("challenge")).into();
        }
        connection.send(1, identify).await?;
        connection.next(2).await?;
        Ok(connection)
    }
}

/// Prove that we know the password without sending it.
fn answer(password: &str, salt: &str, challenge: &str) -> String {
    let hash = |text: String| BASE64_STANDARD.encode(Sha256::digest(text));
    let secret = hash(format!("{password}{salt}"));
    hash(format!("{secret}{challenge}"))
}

impl Connection {
    async fn send(&mut self, op: u8, data: Value) -> ObsResult<()> {
        let message = Message::text(json!({ "op": op, "d": data }).to_string());
        self.socket.send(message).await.map_err(|_| "OBS closed the connection.".into())
    }

    /// Wait for a message of this kind.
    async fn next(&mut self, op: u8) -> ObsResult<Value> {
        let wait = async {
            loop {
                match self.socket.next().await {
                    Some(Ok(Message::Text(text))) => {
                        let mut message: Value =
                            serde_json::from_str(&text).map_err(|_| "This does not seem to be OBS.")?;
                        if message["op"] == op {
                            return Ok(message["d"].take());
                        }
                    }
                    Some(Ok(Message::Close(Some(frame)))) if u16::from(frame.code) == WRONG_PASSWORD => {
                        return Err("OBS refused the password.");
                    }
                    Some(Ok(Message::Close(_)) | Err(_)) | None => return Err("OBS closed the connection."),
                    Some(Ok(_)) => {}
                }
            }
        };
        match tokio::time::timeout(TIMEOUT, wait).await {
            Ok(result) => result.map_err(Into::into),
            Err(_) => Err("OBS took too long to answer.".into()),
        }
    }

    async fn request(&mut self, kind: &str, data: Value) -> ObsResult<Value> {
        self.send(6, json!({ "requestType": kind, "requestId": kind, "requestData": data })).await?;
        let mut response = self.next(7).await?;
        if response["requestStatus"]["result"] != true {
            let reason = response["requestStatus"]["comment"].as_str().unwrap_or("no reason given");
            return Err(format!("OBS refused: {reason}"));
        }
        Ok(response["responseData"].take())
    }

    pub async fn scenes(&mut self) -> ObsResult<Vec<Scene>> {
        let list = self.request("GetSceneList", json!({})).await?;
        let names = |list: &Value, key: &str| -> Vec<String> {
            let items = list.as_array().into_iter().flatten();
            // OBS counts from the bottom of its lists.
            items.rev().filter_map(|item| item[key].as_str().map(Into::into)).collect()
        };
        let mut scenes = Vec::new();
        for name in names(&list["scenes"], "sceneName") {
            let items = self.request("GetSceneItemList", json!({ "sceneName": name })).await?;
            scenes.push(Scene { sources: names(&items["sceneItems"], "sourceName"), name });
        }
        Ok(scenes)
    }

    pub async fn switch_to(&mut self, scene: &str) -> ObsResult<()> {
        self.request("SetCurrentProgramScene", json!({ "sceneName": scene })).await.map(drop)
    }

    pub async fn control(&mut self, command: ObsCommand) -> ObsResult<()> {
        let request = match command {
            ObsCommand::StartRecord => "StartRecord",
            ObsCommand::StopRecord => "StopRecord",
            ObsCommand::PauseRecord => "PauseRecord",
            ObsCommand::ResumeRecord => "ResumeRecord",
            ObsCommand::StartReplay => "StartReplayBuffer",
            ObsCommand::StopReplay => "StopReplayBuffer",
            ObsCommand::SaveReplay => "SaveReplayBuffer",
            ObsCommand::StartStream => "StartStream",
            ObsCommand::StopStream => "StopStream",
            ObsCommand::StartCamera => "StartVirtualCam",
            ObsCommand::StopCamera => "StopVirtualCam",
        };
        self.request(request, json!({})).await.map(drop)
    }

    pub async fn set_text(&mut self, source: &str, text: &str) -> ObsResult<()> {
        let change = json!({ "inputName": source, "inputSettings": { "text": text }, "overlay": true });
        self.request("SetInputSettings", change).await.map(drop)
    }

    pub async fn set_filter(&mut self, source: &str, filter: &str, enabled: bool) -> ObsResult<()> {
        let change = json!({ "sourceName": source, "filterName": filter, "filterEnabled": enabled });
        self.request("SetSourceFilterEnabled", change).await.map(drop)
    }

    pub async fn set_mute(&mut self, source: &str, mute: bool) -> ObsResult<()> {
        self.request("SetInputMute", json!({ "inputName": source, "inputMuted": mute })).await.map(drop)
    }

    pub async fn show(&mut self, scene: &str, source: &str, show: bool) -> ObsResult<()> {
        let item = self.request("GetSceneItemId", json!({ "sceneName": scene, "sourceName": source })).await?;
        let change = json!({ "sceneName": scene, "sceneItemId": item["sceneItemId"], "sceneItemEnabled": show });
        self.request("SetSceneItemEnabled", change).await.map(drop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_host_and_a_port_make_an_address() {
        for good in ["localhost:4455", "192.168.1.20:4455", "[::1]:4455", "pc.local:4455"] {
            assert!(Obs::is_address(good), "{good}");
        }
        for bad in ["", "localhost", "localhost:4455/x", "ws://localhost:4455", "me@pc:4455", "pc:4455?x", "a b:1"] {
            assert!(!Obs::is_address(bad), "{bad}");
        }
    }
}
