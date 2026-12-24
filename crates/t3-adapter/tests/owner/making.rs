//! Making a bot from the app.

use client_contract::{
    Acts, BotMade, ComputerState, FolderChoice, FolderPath, FreshFolder, MakeBot, NewFolderName,
    Publishes, Reply, Strength, UseFolder,
};

use super::client::Client;
use super::{Duration, Owner, soon, text};

pub fn fresh(name: &str) -> FolderChoice {
    FolderChoice::Fresh(FreshFolder {
        name: NewFolderName(name.into()),
    })
}

pub fn there(path: &str) -> FolderChoice {
    FolderChoice::Use(UseFolder {
        path: FolderPath(path.into()),
    })
}

/// A bot of the client's space that acts at once, with the look of the first one there.
pub async fn asks_for(client: &mut Client, name: &str, folder: FolderChoice) -> MakeBot {
    let state = client.state().await;
    MakeBot {
        space_id: state.spaces.expect("spaces")[0].space_id.clone(),
        name: text(name),
        job: text("Convites"),
        look: state.bots[0].look.clone(),
        folder,
        acts: Acts::Directly,
        publishes: Publishes::AsksToSend,
        strength: Strength::Fastest,
        role: None,
    }
}

pub fn made(reply: &Reply) -> &BotMade {
    match reply {
        Reply::BotMade(made) => made,
        other => panic!("no bot: {other:?}"),
    }
}

/// Waits until the clients hear that the computer is there.
pub async fn until_reachable(owner: &mut Owner) {
    soon(async {
        while owner.client.state().await.computer != Some(ComputerState::Reachable) {
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
    })
    .await;
}
