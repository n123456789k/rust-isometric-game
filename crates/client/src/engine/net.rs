use crossbeam_channel::{Receiver, unbounded};

#[derive(Debug, Clone)]
pub struct Endpoint {
    pub url: String,
    pub subprotocol: String,
    pub origin: Option<String>,
}

#[derive(Debug)]
pub enum NetEvent {
    Opened,
    Data(Vec<u8>),
    Closed(String),
}

pub struct Transport {
    pub events: Receiver<NetEvent>,
    #[cfg(not(target_arch = "wasm32"))]
    outgoing: tokio::sync::mpsc::UnboundedSender<Vec<u8>>,
}

#[cfg(not(target_arch = "wasm32"))]
impl Transport {
    pub fn connect(endpoint: Endpoint) -> Self {
        use tokio::sync::mpsc;
        let (outgoing, out_rx) = mpsc::unbounded_channel::<Vec<u8>>();
        let (event_tx, events) = unbounded();
        std::thread::Builder::new()
            .name("net".into())
            .spawn(move || {
                let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("net runtime");
                let reason = match runtime.block_on(run(endpoint, out_rx, event_tx.clone())) {
                    Ok(()) => "closed".to_string(),
                    Err(e) => e,
                };
                let _ = event_tx.send(NetEvent::Closed(reason));
            })
            .expect("spawn net thread");
        Self { events, outgoing }
    }

    pub fn send(&self, bytes: Vec<u8>) {
        let _ = self.outgoing.send(bytes);
    }
}

#[cfg(not(target_arch = "wasm32"))]
async fn run(
    endpoint: Endpoint,
    mut out: tokio::sync::mpsc::UnboundedReceiver<Vec<u8>>,
    events: crossbeam_channel::Sender<NetEvent>,
) -> Result<(), String> {
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::Message;
    use tokio_tungstenite::tungstenite::client::ClientRequestBuilder;
    use tokio_tungstenite::tungstenite::http::Uri;

    let uri: Uri = endpoint.url.parse().map_err(|e| format!("bad url: {e}"))?;
    let mut request = ClientRequestBuilder::new(uri).with_sub_protocol(endpoint.subprotocol.clone());
    if let Some(origin) = &endpoint.origin {
        request = request.with_header("Origin", origin.clone());
    }
    let (socket, response) = tokio_tungstenite::connect_async(request).await.map_err(|e| format!("connect: {e}"))?;
    let agreed = response.headers().get("sec-websocket-protocol").and_then(|v| v.to_str().ok());
    if agreed != Some(endpoint.subprotocol.as_str()) {
        let mut socket = socket;
        let _ = socket.close(None).await;
        return Err("WebSocket subprotocol was not negotiated".into());
    }
    events.send(NetEvent::Opened).map_err(|_| "client gone")?;
    let (mut sink, mut stream) = socket.split();
    let writer = async move {
        while let Some(bytes) = out.recv().await {
            sink.send(Message::Binary(bytes.into())).await.map_err(|e| format!("send: {e}"))?;
        }
        let _ = sink.close().await;
        Ok::<(), String>(())
    };
    let reader = async move {
        loop {
            match stream.next().await {
                Some(Ok(Message::Binary(data))) => events.send(NetEvent::Data(data.to_vec())).map_err(|_| "client gone")?,
                Some(Ok(Message::Text(text))) => events.send(NetEvent::Data(text.as_bytes().to_vec())).map_err(|_| "client gone")?,
                Some(Ok(Message::Close(frame))) => {
                    return Err(frame.map_or("server closed".into(), |f| format!("server closed: {}", f.reason)));
                }
                Some(Ok(_)) => {}
                Some(Err(e)) => return Err(format!("read: {e}")),
                None => return Err("read: connection closed".into()),
            }
        }
    };
    tokio::select! {
        result = writer => result,
        result = reader => result,
    }
}

#[cfg(target_arch = "wasm32")]
mod web {
    use std::cell::RefCell;
    use std::collections::VecDeque;

    use crossbeam_channel::{Sender, unbounded};
    use wasm_bindgen::JsCast;
    use wasm_bindgen::closure::Closure;
    use web_sys::{BinaryType, MessageEvent, WebSocket};

    use super::{Endpoint, NetEvent, Transport};

    const OPEN: u16 = 1;

    thread_local! {
        static SOCKET: RefCell<Option<WebSocket>> = const { RefCell::new(None) };
        static QUEUE: RefCell<VecDeque<Vec<u8>>> = const { RefCell::new(VecDeque::new()) };
        // The browser keeps the listeners but not the closures they wrap, so the
        // closures have to outlive the call that registers them.
        static KEEP: RefCell<Vec<Closure<dyn FnMut(web_sys::Event)>>> = const { RefCell::new(Vec::new()) };
    }

    impl Transport {
        pub fn connect(endpoint: Endpoint) -> Self {
            let (event_tx, events) = unbounded();
            // The subprotocol has to be offered, or the browser rejects the
            // hotel's Sec-WebSocket-Protocol response header.
            let socket = WebSocket::new_with_str(&endpoint.url, &endpoint.subprotocol).expect("websocket url");
            socket.set_binary_type(BinaryType::Arraybuffer);
            register(&socket, event_tx, endpoint.subprotocol.clone());
            SOCKET.with(|slot| *slot.borrow_mut() = Some(socket));
            Self { events }
        }

        pub fn send(&self, bytes: Vec<u8>) {
            SOCKET.with(|slot| {
                let socket = slot.borrow();
                let Some(socket) = socket.as_ref() else { return };
                if socket.ready_state() == OPEN {
                    let _ = socket.send_with_u8_array(&bytes);
                } else {
                    QUEUE.with(|queue| queue.borrow_mut().push_back(bytes));
                }
            });
        }
    }

    fn register(socket: &WebSocket, events: Sender<NetEvent>, subprotocol: String) {
        let open = {
            let (events, socket) = (events.clone(), socket.clone());
            Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
                if socket.protocol() != subprotocol {
                    let _ = events.send(NetEvent::Closed("WebSocket subprotocol was not negotiated".into()));
                    return;
                }
                let _ = events.send(NetEvent::Opened);
                QUEUE.with(|queue| {
                    let mut queue = queue.borrow_mut();
                    while let Some(bytes) = queue.pop_front() {
                        let _ = socket.send_with_u8_array(&bytes);
                    }
                });
            })
        };
        let message = {
            let events = events.clone();
            Closure::<dyn FnMut(web_sys::Event)>::new(move |event: web_sys::Event| {
                let Ok(event) = event.dyn_into::<MessageEvent>() else { return };
                let data = event.data();
                if let Some(text) = data.as_string() {
                    let _ = events.send(NetEvent::Data(text.into_bytes()));
                } else if let Ok(buffer) = data.dyn_into::<js_sys::ArrayBuffer>() {
                    let _ = events.send(NetEvent::Data(js_sys::Uint8Array::new(&buffer).to_vec()));
                }
            })
        };
        let close = {
            let events = events.clone();
            Closure::<dyn FnMut(web_sys::Event)>::new(move |event: web_sys::Event| {
                let reason = event
                    .dyn_into::<web_sys::CloseEvent>()
                    .ok()
                    .map(|event| format!("server closed: {}", event.reason()))
                    .unwrap_or_else(|| "connection closed".into());
                let _ = events.send(NetEvent::Closed(reason));
            })
        };
        let error = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
            let _ = events.send(NetEvent::Closed("websocket error".into()));
        });

        socket.set_onopen(Some(open.as_ref().unchecked_ref()));
        socket.set_onmessage(Some(message.as_ref().unchecked_ref()));
        socket.set_onclose(Some(close.as_ref().unchecked_ref()));
        socket.set_onerror(Some(error.as_ref().unchecked_ref()));

        KEEP.with(|keep| {
            let mut keep = keep.borrow_mut();
            keep.clear();
            keep.extend([open, message, close, error]);
        });
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use std::sync::mpsc::channel;
    use std::time::Duration;

    use futures_util::{SinkExt, StreamExt};
    use tokio::net::TcpListener;
    use tokio_tungstenite::tungstenite::Message;
    use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};
    use tokio_tungstenite::tungstenite::protocol::CloseFrame;
    use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;

    use super::*;

    const TIMEOUT: Duration = Duration::from_secs(5);

    fn spawn_server(
        script: impl AsyncFnOnce(tokio_tungstenite::WebSocketStream<tokio::net::TcpStream>) + Send + 'static,
    ) -> (u16, std::thread::JoinHandle<()>) {
        let (port_tx, port_rx) = channel();
        let thread = std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
            runtime.block_on(async move {
                let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
                port_tx.send(listener.local_addr().unwrap().port()).unwrap();
                let (stream, _) = listener.accept().await.unwrap();
                let socket = tokio_tungstenite::accept_hdr_async(stream, |_: &Request, mut response: Response| {
                    response.headers_mut().insert("Sec-WebSocket-Protocol", "test".parse().unwrap());
                    Ok(response)
                })
                .await
                .unwrap();
                script(socket).await;
            });
        });
        (port_rx.recv().unwrap(), thread)
    }

    fn endpoint(port: u16) -> Endpoint {
        Endpoint { url: format!("ws://127.0.0.1:{port}/websocket"), subprotocol: "test".into(), origin: None }
    }

    fn next(transport: &Transport) -> NetEvent {
        transport.events.recv_timeout(TIMEOUT).expect("network event")
    }

    #[test]
    fn stays_connected_across_idle_roundtrips_and_server_close() {
        let (port, server) = spawn_server(async |mut socket| {
            tokio::time::sleep(Duration::from_millis(300)).await;
            socket.send(Message::Binary(b"hello".as_slice().into())).await.unwrap();
            match StreamExt::next(&mut socket).await.unwrap().unwrap() {
                Message::Binary(data) => assert_eq!(&data[..], b"ping"),
                other => panic!("unexpected client message: {other:?}"),
            }
            socket.send(Message::Binary(b"pong".as_slice().into())).await.unwrap();
            let frame = CloseFrame { code: CloseCode::Normal, reason: "bye".into() };
            socket.send(Message::Close(Some(frame))).await.unwrap();
        });
        let transport = Transport::connect(endpoint(port));
        assert!(matches!(next(&transport), NetEvent::Opened));
        match next(&transport) {
            NetEvent::Data(data) => assert_eq!(data, b"hello"),
            other => panic!("unexpected event: {other:?}"),
        }
        transport.send(b"ping".to_vec());
        match next(&transport) {
            NetEvent::Data(data) => assert_eq!(data, b"pong"),
            other => panic!("unexpected event: {other:?}"),
        }
        match next(&transport) {
            NetEvent::Closed(reason) => assert_eq!(reason, "server closed: bye"),
            other => panic!("unexpected event: {other:?}"),
        }
        server.join().unwrap();
    }

    #[test]
    fn drop_closes_the_connection() {
        let (port, server) = spawn_server(async |mut socket| {
            loop {
                match StreamExt::next(&mut socket).await {
                    None | Some(Err(_)) | Some(Ok(Message::Close(_))) => return,
                    Some(Ok(_)) => {}
                }
            }
        });
        let transport = Transport::connect(endpoint(port));
        assert!(matches!(next(&transport), NetEvent::Opened));
        drop(transport);
        server.join().unwrap();
    }
}
