//! The client: one WebSocket for RPC, plain HTTP for the environment, uploads, and downloads.

use crate::error::Result;
use crate::ids::AttachmentId;
use crate::model::{Attachment, EnvironmentDescriptor};
use crate::rpc::{Rpc, StreamRpc};
use crate::secret::SessionToken;
use std::marker::PhantomData;
use std::time::Duration;
use url::Url;

/// Where a T3 Code server listens, such as `http://127.0.0.1:41234`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint(Url);

impl Endpoint {
    pub fn parse(text: &str) -> Result<Self> {
        todo!("parse {text}")
    }
}

/// Reads the environment descriptor. It needs no session.
pub async fn environment(endpoint: &Endpoint) -> Result<EnvironmentDescriptor> {
    todo!("environment {endpoint:?}")
}

#[derive(Clone)]
pub struct T3Client;

impl T3Client {
    pub async fn connect(endpoint: &Endpoint, token: &SessionToken) -> Result<Self> {
        todo!("connect {endpoint:?} {token:?}")
    }

    pub fn with_timeout(self, timeout: Duration) -> Self {
        todo!("{timeout:?}")
    }

    pub async fn call<R: Rpc>(&self, request: R) -> Result<R::Response> {
        let _ = request;
        todo!("call {}", R::TAG)
    }

    pub async fn subscribe<R: StreamRpc>(&self, request: R) -> Result<Subscription<R::Item>> {
        let _ = request;
        todo!("subscribe {}", R::TAG)
    }

    pub async fn upload_attachment(
        &self,
        name: &str,
        mime_type: &str,
        bytes: Vec<u8>,
    ) -> Result<Attachment> {
        todo!("upload {name} {mime_type} {}", bytes.len())
    }

    pub async fn download_asset(&self, attachment_id: &AttachmentId) -> Result<Vec<u8>> {
        todo!("download {attachment_id}")
    }
}

pub struct Subscription<T>(PhantomData<T>);

impl<T> Subscription<T> {
    pub async fn next(&mut self) -> Option<Result<T>> {
        todo!("next")
    }
}
