//! A model at an address that speaks OpenAI's format (SoloLM, Ollama, llama.cpp…), through
//! `ureq`: one thread for each answer, so no Tokio.

use std::io::Read;
use std::sync::mpsc::{Receiver, Sender, channel};

use futures::StreamExt;
use rig_core::DynModel;
use rig_core::completion::CompletionRequest;
use rig_core::http_client::{
    BoxedStream, Bytes, Error, HttpClientExt, LazyBody, MultipartForm, Request, Response, StreamingResponse,
};
use rig_core::operation::Completion;
use rig_core::providers::openai::OpenAIConfig;
use rig_core::streaming::{Item, StreamEvent};

use crate::assistant::{Heard, Model};

/// One answer's error, at most.
const MAX_ERROR_BYTES: u64 = 64 * 1024;

/// Bytes read at once.
const CHUNK: usize = 8 * 1024;

pub struct HttpModel {
    model: DynModel<Completion>,
    wake: std::sync::Arc<dyn Fn() + Send + Sync>,
}

impl HttpModel {
    /// `wake` is called each time something comes (a window asks for a frame).
    pub fn new(address: &str, key: &str, model: &str, wake: impl Fn() + Send + Sync + 'static) -> Self {
        let client = OpenAIConfig::new(key).with_base_url(address).connect(Ureq::new());
        HttpModel { model: client.chat(model).erase(), wake: std::sync::Arc::new(wake) }
    }
}

impl Model for HttpModel {
    fn ask(&self, request: CompletionRequest) -> Receiver<Heard> {
        let (say, heard) = channel();
        let (model, wake) = (self.model.clone(), self.wake.clone());
        std::thread::spawn(move || {
            let end = match futures::executor::block_on(stream(&model, request, &say, &*wake)) {
                Ok(end) => end,
                Err(error) => Heard::Failed(error),
            };
            let _ = say.send(end);
            wake();
        });
        heard
    }
}

async fn stream(
    model: &DynModel<Completion>,
    request: CompletionRequest,
    say: &Sender<Heard>,
    wake: &(dyn Fn() + Send + Sync),
) -> Result<Heard, String> {
    let mut reply = model.stream(request).map_err(|e| e.to_string())?;
    while let Some(item) = reply.next().await {
        if let Item::Event(StreamEvent::Text { text, .. }) = item.map_err(|e| e.to_string())? {
            say.send(Heard::Text(text)).map_err(|_| "cancelled".to_string())?;
            wake();
        }
    }
    reply.finish().await.map(|r| Heard::Done(Box::new(r))).map_err(|e| e.to_string())
}

/// Rig's door to the network, on `ureq`: it waits, which is fine on a thread of its own.
#[derive(Clone)]
struct Ureq(ureq::Agent);

impl Ureq {
    fn new() -> Self {
        Ureq(ureq::Agent::config_builder().http_status_as_error(false).build().into())
    }

    #[allow(clippy::result_large_err, reason = "the error is Rig's, and its trait asks for it")]
    fn call(&self, request: Request<Bytes>) -> Result<Response<ureq::Body>, Error> {
        let answer = self.0.run(request.map(|body| body.to_vec())).map_err(Error::transient)?;
        if answer.status().is_success() {
            return Ok(answer);
        }
        let (parts, mut body) = answer.into_parts();
        let text = body.with_config().limit(MAX_ERROR_BYTES).lossy_utf8(true).read_to_string().unwrap_or_default();
        Err(Error::non_success_with_details(parts.status, parts.headers, text))
    }
}

impl HttpClientExt for Ureq {
    fn send(
        &self,
        request: Request<Bytes>,
    ) -> impl Future<Output = Result<Response<LazyBody>, Error>> + Send + 'static {
        let client = self.clone();
        async move {
            let (parts, mut body) = client.call(request)?.into_parts();
            let read = async move { body.read_to_vec().map(Bytes::from).map_err(Error::transient) };
            Ok(Response::from_parts(parts, Box::pin(read) as LazyBody))
        }
    }

    async fn send_streaming(&self, request: Request<Bytes>) -> Result<StreamingResponse, Error> {
        let (parts, body) = self.call(request)?.into_parts();
        let mut reader = body.into_reader();
        let chunks = futures::stream::iter(std::iter::from_fn(move || {
            let mut chunk = vec![0; CHUNK];
            match reader.read(&mut chunk) {
                Ok(0) => None,
                Ok(n) => {
                    chunk.truncate(n);
                    Some(Ok(Bytes::from(chunk)))
                }
                Err(error) => Some(Err(Error::transient(error))),
            }
        }));
        Ok(Response::from_parts(parts, Box::pin(chunks) as BoxedStream))
    }

    fn send_multipart(
        &self,
        _: Request<MultipartForm>,
    ) -> impl Future<Output = Result<Response<LazyBody>, Error>> + Send + 'static {
        std::future::ready(Err(Error::permanent("multipart requests aren't needed here")))
    }
}
