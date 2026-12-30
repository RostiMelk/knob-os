//! Enough of DTLS 1.2 (RFC 6347) for a gateway one shares a key with: only
//! `TLS_PSK_WITH_AES_128_CCM_8`, only as the client. That's all these speak,
//! and what the knob has for the web can't do it.

use alloc::collections::VecDeque;
use alloc::vec;
use alloc::vec::Vec;

use aes::Aes128;
use ccm::aead::consts::{U8, U12};
use ccm::aead::{Aead, KeyInit, Payload};
use embassy_time::{Duration, with_timeout};
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};

use crate::net::{Trouble, Wire};

const SUITE: [u8; 2] = [0xc0, 0xa8];
const VERSION: [u8; 2] = [0xfe, 0xfd];
/// Nothing either side says is longer.
const MOST: usize = 1500;

const CHANGE_CIPHER: u8 = 20;
const ALERT: u8 = 21;
const HANDSHAKE: u8 = 22;
const DATA: u8 = 23;

const CLIENT_HELLO: u8 = 1;
const SERVER_HELLO: u8 = 2;
const HELLO_VERIFY: u8 = 3;
const KEY_HINT: u8 = 12;
const SERVER_DONE: u8 = 14;
const KEY_EXCHANGE: u8 = 16;
const FINISHED: u8 = 20;

/// One direction of what's been agreed on.
struct Lock {
    cipher: ccm::Ccm<Aes128, U8, U12>,
    salt: [u8; 4],
}

impl Lock {
    fn new(key: &[u8], salt: &[u8]) -> Lock {
        let cipher = ccm::Ccm::new_from_slice(key).expect("16 bytes");
        Lock { cipher, salt: salt.try_into().expect("4 bytes") }
    }

    /// `number` is the record's, its epoch included.
    fn around<R>(&self, number: [u8; 8], kind: u8, length: usize, f: impl FnOnce([u8; 12], [u8; 13]) -> R) -> R {
        let mut nonce = [0; 12];
        nonce[..4].copy_from_slice(&self.salt);
        nonce[4..].copy_from_slice(&number);
        let mut about = [0; 13];
        about[..8].copy_from_slice(&number);
        about[8] = kind;
        about[9..11].copy_from_slice(&VERSION);
        about[11..].copy_from_slice(&(length as u16).to_be_bytes());
        f(nonce, about)
    }

    fn shut(&self, number: [u8; 8], kind: u8, msg: &[u8]) -> Vec<u8> {
        let shut = self.around(number, kind, msg.len(), |nonce, aad| self.cipher.encrypt(&nonce.into(), Payload { msg, aad: &aad }));
        [&number[..], &shut.expect("short enough")].concat()
    }

    fn open(&self, number: [u8; 8], kind: u8, shut: &[u8]) -> Option<Vec<u8>> {
        let (sent, msg) = shut.split_at_checked(8)?;
        let length = msg.len().checked_sub(8)?;
        self.around(number, kind, length, |mut nonce, aad| {
            nonce[4..].copy_from_slice(sent);
            self.cipher.decrypt(&nonce.into(), Payload { msg, aad: &aad }).ok()
        })
    }
}

/// `P_SHA256` of RFC 5246.
fn stretch(secret: &[u8], label: &str, seed: &[u8], length: usize) -> Vec<u8> {
    let sign = |parts: &[&[u8]]| {
        let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(secret).expect("any length will do");
        parts.iter().for_each(|p| mac.update(p));
        mac.finalize().into_bytes()
    };
    let mut out = Vec::new();
    let mut a = sign(&[label.as_bytes(), seed]);
    while out.len() < length {
        out.extend_from_slice(&sign(&[&a, label.as_bytes(), seed]));
        a = sign(&[&a]);
    }
    out.truncate(length);
    out
}

struct Record {
    kind: u8,
    locked: bool,
    body: Vec<u8>,
}

/// A connection where everything said is secret, but any of it can get lost.
pub struct Session<W> {
    wire: W,
    ours: Option<Lock>,
    theirs: Option<Lock>,
    /// How many records we sent, before and after locking up.
    sent: [u64; 2],
}

impl<W: Wire> Session<W> {
    async fn send(&mut self, kind: u8, body: &[u8], locked: bool) -> Result<(), Trouble> {
        let record = self.record(kind, body, locked);
        self.wire.send(&record).await
    }

    fn record(&mut self, kind: u8, body: &[u8], locked: bool) -> Vec<u8> {
        let number = ((locked as u64) << 48 | self.sent[locked as usize]).to_be_bytes();
        self.sent[locked as usize] += 1;
        let shut = self.ours.as_ref().filter(|_| locked).map(|lock| lock.shut(number, kind, body));
        let body = shut.as_deref().unwrap_or(body);
        [&[kind], &VERSION[..], &number, &(body.len() as u16).to_be_bytes(), body].concat()
    }

    /// The next few, those that are what they claim to be.
    async fn hear(&self) -> Result<Vec<Record>, Trouble> {
        let mut buf = vec![0; MOST];
        let n = self.wire.hear(&mut buf).await?;
        let mut rest = &buf[..n];
        let mut out = Vec::new();
        while let Some((head, after)) = rest.split_at_checked(13) {
            let number: [u8; 8] = head[3..11].try_into().expect("8 bytes");
            let Some((body, next)) = after.split_at_checked(u16::from_be_bytes([head[11], head[12]]) as usize) else { break };
            rest = next;
            let locked = number[1] == 1;
            let body = match &self.theirs {
                Some(lock) if locked => lock.open(number, head[0], body),
                _ if locked => None,
                _ => Some(body.to_vec()),
            };
            out.extend(body.map(|body| Record { kind: head[0], locked, body }));
        }
        Ok(out)
    }

    pub async fn say(&mut self, data: &[u8]) -> Result<(), Trouble> {
        self.send(DATA, data, true).await
    }

    /// What they say next, however long that takes.
    pub async fn listen(&self) -> Result<Vec<u8>, Trouble> {
        loop {
            for record in self.hear().await?.into_iter().filter(|r| r.locked) {
                match record.kind {
                    DATA => return Ok(record.body),
                    ALERT => return Err(Trouble::Unreachable),
                    _ => {}
                }
            }
        }
    }
}

/// Agreeing on the keys.
struct Greeting<W> {
    session: Session<W>,
    /// What we said last. It's said again until there's an answer.
    said: Vec<(u8, Vec<u8>, bool)>,
    heard: VecDeque<Vec<u8>>,
    /// Which of their messages is next, and which of ours.
    next: (u16, u16),
    /// Everything so far, which both sides sign at the end.
    all: Sha256,
}

impl<W: Wire> Greeting<W> {
    fn message(&mut self, kind: u8, body: &[u8]) -> Vec<u8> {
        let length = (body.len() as u32).to_be_bytes();
        let number = self.next.1.to_be_bytes();
        self.next.1 += 1;
        let whole = [&[kind], &length[1..], &number, &[0; 3], &length[1..], body].concat();
        self.all.update(&whole);
        whole
    }

    async fn say(&mut self, what: Vec<(u8, Vec<u8>, bool)>) -> Result<(), Trouble> {
        self.said = what;
        self.repeat().await
    }

    async fn repeat(&mut self) -> Result<(), Trouble> {
        for (kind, body, locked) in &self.said {
            self.session.send(*kind, body, *locked).await?;
        }
        Ok(())
    }

    /// Their next message: what kind, and what it says.
    async fn hear(&mut self) -> Result<(u8, Vec<u8>), Trouble> {
        let mut wait = Duration::from_secs(1);
        loop {
            if let Some(whole) = self.heard.pop_front() {
                // The two they sign are theirs without themselves.
                if !matches!(whole[0], HELLO_VERIFY | FINISHED) {
                    self.all.update(&whole);
                }
                return Ok((whole[0], whole[12..].to_vec()));
            }
            let Ok(records) = with_timeout(wait, self.session.hear()).await else {
                if wait >= Duration::from_secs(4) {
                    return Err(Trouble::Slow);
                }
                wait *= 2;
                self.repeat().await?;
                continue;
            };
            for record in records? {
                match record.kind {
                    ALERT if record.body.first() == Some(&2) => return Err(Trouble::Refused),
                    HANDSHAKE => self.take(&record)?,
                    _ => {}
                }
            }
        }
    }

    /// Those that come twice or too early are dropped. They come again.
    fn take(&mut self, record: &Record) -> Result<(), Trouble> {
        let mut rest = &record.body[..];
        while let Some(head) = rest.get(..12) {
            let length = |i: usize| u32::from_be_bytes([0, head[i], head[i + 1], head[i + 2]]) as usize;
            // None of what they have to say needs more than one packet.
            if length(6) != 0 || length(9) != length(1) {
                return Err(Trouble::Garbled);
            }
            let (whole, next) = rest.split_at_checked(12 + length(1)).ok_or(Trouble::Garbled)?;
            rest = next;
            if u16::from_be_bytes([head[4], head[5]]) == self.next.0 && record.locked == (head[0] == FINISHED) {
                self.next.0 += 1;
                self.heard.push_back(whole.to_vec());
            }
        }
        Ok(())
    }

    fn so_far(&self) -> Vec<u8> {
        self.all.clone().finalize().to_vec()
    }
}

fn hello(ours: &[u8; 32], cookie: &[u8]) -> Vec<u8> {
    let around = [&[0, cookie.len() as u8], cookie, &[0, 2], &SUITE, &[1, 0]].concat();
    [&VERSION[..], ours, &around].concat()
}

/// Fails with `Refused` or `Slow` for a wrong key: not everyone says so.
pub async fn connect<W: Wire>(wire: W, who: &str, key: &[u8], random: impl Fn() -> u32) -> Result<Session<W>, Trouble> {
    let mut ours = [0; 32];
    ours.chunks_mut(4).for_each(|c| c.copy_from_slice(&random().to_be_bytes()));
    let session = Session { wire, ours: None, theirs: None, sent: [0; 2] };
    let mut g = Greeting { session, said: Vec::new(), heard: VecDeque::new(), next: (0, 0), all: Sha256::new() };

    let first = g.message(CLIENT_HELLO, &hello(&ours, &[]));
    g.say(vec![(HANDSHAKE, first, false)]).await?;
    let mut answer = g.hear().await?;
    if answer.0 == HELLO_VERIFY {
        let cookie = answer.1.get(3..).ok_or(Trouble::Garbled)?;
        // From here on it counts.
        g.all = Sha256::new();
        let again = g.message(CLIENT_HELLO, &hello(&ours, cookie));
        g.say(vec![(HANDSHAKE, again, false)]).await?;
        answer = g.hear().await?;
    }
    let (SERVER_HELLO, about) = answer else { return Err(Trouble::Garbled) };
    let theirs = about.get(2..34).ok_or(Trouble::Garbled)?;
    let after = 35 + *about.get(34).ok_or(Trouble::Garbled)? as usize;
    if about.get(after..after + 2) != Some(&SUITE) {
        return Err(Trouble::Refused);
    }
    loop {
        match g.hear().await?.0 {
            KEY_HINT => {}
            SERVER_DONE => break,
            _ => return Err(Trouble::Garbled),
        }
    }

    let length = (key.len() as u16).to_be_bytes();
    let secret = [&length[..], &vec![0; key.len()], &length, key].concat();
    let secret = stretch(&secret, "master secret", &[&ours, theirs].concat(), 48);
    let keys = stretch(&secret, "key expansion", &[theirs, &ours].concat(), 40);
    g.session.ours = Some(Lock::new(&keys[..16], &keys[32..36]));
    g.session.theirs = Some(Lock::new(&keys[16..32], &keys[36..]));

    let exchange = g.message(KEY_EXCHANGE, &[&(who.len() as u16).to_be_bytes(), who.as_bytes()].concat());
    let signed = stretch(&secret, "client finished", &g.so_far(), 12);
    let finished = g.message(FINISHED, &signed);
    let expected = stretch(&secret, "server finished", &g.so_far(), 12);
    g.say(vec![(HANDSHAKE, exchange, false), (CHANGE_CIPHER, vec![1], false), (HANDSHAKE, finished, true)]).await?;
    match g.hear().await? {
        (FINISHED, signed) if signed == expected => Ok(g.session),
        _ => Err(Trouble::Refused),
    }
}
