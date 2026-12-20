use std::collections::VecDeque;
use std::sync::Arc;
use web_time::Instant;

use num_bigint::BigUint;

use crate::crypto::{CryptoError, DiffieHellman, Random, Rc4, RsaKey, hex_decode, hex_encode, parse_decimal};
use crate::protocol::Protocol;
use crate::wire::{Deframer, Frame, WireError, Writer};

#[derive(Debug, Clone, Default)]
pub struct Credentials {
    pub ticket: String,
    pub machine_id: String,
    pub fingerprint: String,
    pub client_url: String,
    pub variables_url: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Closed,
    AwaitingPrime,
    AwaitingServerKey,
    Authenticating,
    Ready,
}

#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    #[error(transparent)]
    Wire(#[from] WireError),
    #[error(transparent)]
    Crypto(#[from] CryptoError),
    #[error("the release does not know message {0}")]
    UnknownComposer(&'static str),
    #[error("handshake message {0} was malformed")]
    Handshake(&'static str),
}

#[derive(Debug, Clone)]
pub struct Incoming {
    pub name: &'static str,
    pub frame: Frame,
}

#[derive(Debug, Clone)]
pub enum Notice {
    MachineId(String),
    Disconnected { reason: i32 },
    Authenticated { account_id: i32 },
}

pub struct Session {
    protocol: Arc<Protocol>,
    credentials: Credentials,
    state: State,
    rsa: Option<RsaKey>,
    dh: Option<DiffieHellman>,
    outgoing: Option<Rc4>,
    incoming: Option<Rc4>,
    deframer: Deframer,
    scratch: Vec<u8>,
    held: Vec<(&'static str, Vec<u8>)>,
    transmit: VecDeque<Vec<u8>>,
    inbox: VecDeque<Incoming>,
    notices: VecDeque<Notice>,
    started: Instant,
}

const PLATFORM_HTML: i32 = 8;
const VERSION: i32 = 401;
const DEVICE_DESKTOP: i32 = 4;
const PRE_ENCRYPTION: [&str; 3] = ["ClientHello", "InitDiffieHandshake", "CompleteDiffieHandshake"];

pub fn disconnect_reason(code: i32) -> Option<&'static str> {
    Some(match code {
        -3 => "DISCONNECTED",
        -2 => "MAINTENANCE_BREAK",
        -1 => "UNKNOWN_REASON",
        0 => "LOGOUT",
        1 => "JUST_BANNED",
        2 => "CONCURRENT_LOGIN",
        3 => "CONNECTION_LOST_TO_PEER",
        4 => "AVATAR_IDENTITY_CHANGE",
        5 => "REMOVE_FURNITURE_TOOL",
        10 => "STILL_BANNED",
        11 => "DUAL_LOGIN_BY_USERID",
        12 => "HOTEL_CLOSED",
        13 => "DUAL_LOGIN_BY_IP",
        16 => "PEER_CONNECTION_MISSING",
        17 => "NO_LOGIN_PERMISSION",
        18 => "DUPLICATE_CONNECTION",
        19 => "HOTEL_CLOSING",
        20 => "INCORRECT_PASSWORD",
        22 => "INVALID_LOGIN_TICKET",
        23 => "VERSION_CHECK_URL",
        24 => "VERSION_CHECK_PROPERTY",
        25 => "VERSION_CHECK_MACHINE_ID",
        26 => "NO_MESSENGER_SESSION",
        27 => "USER_NOT_FOUND",
        28 => "CRYPTO_NOT_INITIALIZED",
        29 => "DEV_CRYPTO_NOT_ALLOWED",
        100 => "DUPLICATE_UUID_DETECTED",
        101 => "OLD_SESSION_IN_PROXY",
        102 => "PUBLIC_KEY_NOT_NUMERIC",
        103 => "PUBLIC_KEY_TOO_SHORT",
        104 => "SOCKET_READ_GENERIC",
        105 => "SOCKET_READ_FIRST_BYTE",
        106 => "SOCKET_READ_LENGTH",
        107 => "SOCKET_READ_BODY",
        108 => "SOCKET_READ_POLICY",
        109 => "SOCKET_IO_EXCEPTION",
        110 => "SOCKET_WRONG_CRYPTO",
        111 => "PROXY_RUNTIME_EXCEPTION",
        112 => "IDLE_CONNECTION",
        113 => "PONG_TIMEOUT",
        114 => "IDLE_CONNECTION_NOT_AUTH",
        115 => "IDLE_CONNECTION_NO_USER_ID",
        116 => "WRITE_CLOSED_CHANNEL",
        117 => "SOCKET_WRITE_EXCEPTION_1",
        118 => "SOCKET_WRITE_EXCEPTION_2",
        119 => "SOCKET_WRITE_EXCEPTION_3",
        120 => "TOO_MANY_BYTES_PENDING_WRITE",
        121 => "IDLE_CONNECTION_POLICY_REQUEST",
        122 => "INCOMPATIBLE_CLIENT_VERSION",
        123 => "CREDENTIALS_REMOVED",
        124 => "INSUFFICIENT_SECURITY_LEVEL",
        125 => "TOO_MANY_UNDEFINED_CLIENT_MESSAGES",
        126 => "INVALID_PARAMETER_RANGE",
        _ => return None,
    })
}

impl Session {
    pub fn new(protocol: Arc<Protocol>, credentials: Credentials) -> Self {
        Self {
            protocol,
            credentials,
            state: State::Closed,
            rsa: None,
            dh: None,
            outgoing: None,
            incoming: None,
            deframer: Deframer::default(),
            scratch: Vec::with_capacity(512),
            held: Vec::new(),
            transmit: VecDeque::new(),
            inbox: VecDeque::new(),
            notices: VecDeque::new(),
            started: Instant::now(),
        }
    }

    pub fn state(&self) -> State {
        self.state
    }

    pub fn protocol(&self) -> &Arc<Protocol> {
        &self.protocol
    }

    pub fn open(&mut self) -> Result<(), SessionError> {
        let hello = self.protocol.hello.clone();
        self.compose("ClientHello", |w| {
            w.str(&hello.release).str(&hello.kind).int(PLATFORM_HTML).int(DEVICE_DESKTOP);
            if !hello.capabilities.is_empty() {
                w.int(hello.capabilities.len() as i32);
                for capability in &hello.capabilities {
                    w.str(capability);
                }
            }
        })?;
        if self.protocol.exchange_enabled() {
            self.rsa = Some(RsaKey::from_hex_modulus(&self.protocol.key)?);
            self.state = State::AwaitingPrime;
            self.compose("InitDiffieHandshake", |_| {})
        } else {
            self.authenticate()
        }
    }

    pub fn compose(&mut self, name: &'static str, body: impl FnOnce(&mut Writer)) -> Result<(), SessionError> {
        let mut buf = std::mem::take(&mut self.scratch);
        buf.clear();
        let mut w = Writer::begin(&mut buf, 0);
        body(&mut w);
        w.finish();
        let result = self.send_frame(name, &mut buf);
        self.scratch = buf;
        result
    }

    pub fn send_frame(&mut self, name: &'static str, frame: &mut [u8]) -> Result<(), SessionError> {
        let id = self.protocol.composer_id(name).ok_or(SessionError::UnknownComposer(name))?;
        frame[4..6].copy_from_slice(&id.to_be_bytes());
        let allowed = self.state == State::Ready || PRE_ENCRYPTION.contains(&name) || (self.state == State::Authenticating);
        if !allowed {
            self.held.push((name, frame.to_vec()));
            return Ok(());
        }
        let mut bytes = frame.to_vec();
        if let Some(rc4) = self.outgoing.as_mut() {
            rc4.apply(&mut bytes);
        }
        self.transmit.push_back(bytes);
        Ok(())
    }

    pub fn receive(&mut self, data: &[u8], rng: &mut impl Random) -> Result<(), SessionError> {
        let start = self.deframer.pending_mut().len();
        self.deframer.push(data);
        if let Some(rc4) = self.incoming.as_mut() {
            rc4.apply(&mut self.deframer.pending_mut()[start..]);
        }
        while let Some(frame) = self.deframer.next_frame()? {
            let Some(name) = self.protocol.event_name(frame.id) else {
                continue;
            };
            if !self.handle_core(name, &frame, rng)? {
                self.inbox.push_back(Incoming { name, frame });
            }
        }
        Ok(())
    }

    fn handle_core(&mut self, name: &'static str, frame: &Frame, rng: &mut impl Random) -> Result<bool, SessionError> {
        let mut r = frame.reader();
        match name {
            "Ping" => {
                self.compose("Pong", |_| {})?;
                Ok(true)
            }
            "InitDiffieHandshake" if self.state == State::AwaitingPrime => {
                let prime = r.string().map_err(|_| SessionError::Handshake(name))?;
                let generator = r.string().map_err(|_| SessionError::Handshake(name))?;
                let rsa = self.rsa.as_ref().ok_or(SessionError::Handshake(name))?;
                let prime = parse_decimal(&rsa.verify(&hex_decode(&prime)?)?)?;
                let generator = parse_decimal(&rsa.verify(&hex_decode(&generator)?)?)?;
                let dh = DiffieHellman::new(prime, generator, rng)?;
                let encrypted = hex_encode(&rsa.encrypt(dh.public_decimal.as_bytes(), rng)?);
                self.dh = Some(dh);
                self.state = State::AwaitingServerKey;
                self.compose("CompleteDiffieHandshake", |w| {
                    w.str(&encrypted);
                })?;
                Ok(true)
            }
            "CompleteDiffieHandshake" if self.state == State::AwaitingServerKey => {
                let key = r.string().map_err(|_| SessionError::Handshake(name))?;
                let server_to_client = r.remaining() > 0 && r.bool().unwrap_or(false);
                let rsa = self.rsa.as_ref().ok_or(SessionError::Handshake(name))?;
                let server_public: BigUint = parse_decimal(&rsa.verify(&hex_decode(&key)?)?)?;
                let shared = self.dh.as_ref().ok_or(SessionError::Handshake(name))?.shared_key(&server_public)?;
                self.outgoing = Some(Rc4::new(&shared));
                if server_to_client {
                    let mut rc4 = Rc4::new(&shared);
                    rc4.apply(&mut self.deframer.pending_mut()[..]);
                    self.incoming = Some(rc4);
                }
                self.dh = None;
                self.authenticate()?;
                Ok(true)
            }
            "DisconnectReason" => {
                let reason = if r.remaining() > 0 { r.int().unwrap_or(-1) } else { -1 };
                self.notices.push_back(Notice::Disconnected { reason });
                Ok(true)
            }
            "UniqueMachineID" => {
                if let Ok(id) = r.string() {
                    self.credentials.machine_id = id.clone();
                    self.notices.push_back(Notice::MachineId(id));
                }
                Ok(true)
            }
            "AuthenticationOK" => {
                let account_id = r.int().unwrap_or_default();
                self.state = State::Ready;
                self.notices.push_back(Notice::Authenticated { account_id });
                self.compose("InfoRetrieve", |_| {})?;
                self.compose("EventLog", |w| {
                    w.str("Login").str("socket").str("client.auth_ok").str("").int(0);
                })?;
                self.compose("GetFurnitureAliases", |_| {})?;
                for (name, mut frame) in std::mem::take(&mut self.held) {
                    self.send_frame(name, &mut frame)?;
                }
                Ok(false)
            }
            _ => Ok(false),
        }
    }

    fn authenticate(&mut self) -> Result<(), SessionError> {
        self.state = State::Authenticating;
        let Credentials { ticket, machine_id, fingerprint, client_url, variables_url } = self.credentials.clone();
        let elapsed = self.started.elapsed().as_millis().min(i32::MAX as u128) as i32;
        self.compose("VersionCheck", |w| {
            w.int(VERSION).str(&client_url).str(&variables_url);
        })?;
        self.compose("UniqueID", |w| {
            w.str(&machine_id).str(&fingerprint).str("WEB/0,0,0,0");
        })?;
        self.compose("SSOTicket", |w| {
            w.str(&ticket).int(elapsed);
        })
    }

    pub fn poll_transmit(&mut self) -> Option<Vec<u8>> {
        self.transmit.pop_front()
    }

    pub fn poll_incoming(&mut self) -> Option<Incoming> {
        self.inbox.pop_front()
    }

    pub fn poll_notice(&mut self) -> Option<Notice> {
        self.notices.pop_front()
    }
}
