//! Rig's door to the network, on `ureq`.

use std::io::Read;

use rig_core::http_client::{
    BoxedStream, Bytes, Error, HttpClientExt, LazyBody, MultipartForm, Request, Response, StreamingResponse,
};

/// An error's text, at most.
const MAX_ERROR_BYTES: u64 = 64 * 1024;

/// One answer, at most: what is said, its envelopes (far longer), the model's thoughts.
const MAX_ANSWER_BYTES: u64 = 256 * 1024 * 1024;

/// Bytes read at once.
const CHUNK: usize = 8 * 1024;

/// It waits, which is fine on a thread of its own.
#[derive(Clone)]
pub struct Ureq(ureq::Agent);

impl Ureq {
    pub fn new() -> Self {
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
        let mut reader = body.into_with_config().limit(MAX_ANSWER_BYTES).reader();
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
