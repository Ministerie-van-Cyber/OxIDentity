//! PC/SC readers.

use crate::{Error, Result, Transport};
use oxidentity_lang::l;
use pcsc::{Context, Disposition, Protocols, ReaderState, Scope, ShareMode, State};
use std::ffi::CString;
use std::time::Duration;

fn err(e: pcsc::Error) -> Error {
    match e {
        pcsc::Error::NoSmartcard | pcsc::Error::RemovedCard => Error::NoCard,
        pcsc::Error::NoService | pcsc::Error::ServiceStopped => Error::Reader(
            l("de smartcard-service (PC/SC) draait niet", "the smart card service (PC/SC) is not running").into(),
        ),
        e => Error::Reader(e.to_string()),
    }
}

pub struct Readers(Context);

impl Readers {
    pub fn new() -> Result<Self> {
        Context::establish(Scope::User).map(Self).map_err(err)
    }

    pub fn list(&self) -> Result<Vec<String>> {
        Ok(self.0.list_readers_owned().map_err(err)?.iter().map(|r| r.to_string_lossy().into_owned()).collect())
    }

    /// Wait until a card is present (`true`) or gone (`false`). Returns whether
    /// that happened within the timeout.
    pub fn wait(&self, reader: &str, present: bool, timeout: Duration) -> Result<bool> {
        let name = CString::new(reader).map_err(|e| Error::Reader(e.to_string()))?;
        let mut st = [ReaderState::new(name, State::UNAWARE)];
        let end = std::time::Instant::now() + timeout;
        loop {
            let left = end.saturating_duration_since(std::time::Instant::now());
            match self.0.get_status_change(left, &mut st) {
                Ok(()) => {}
                Err(pcsc::Error::Timeout) => return Ok(false),
                Err(e) => return Err(err(e)),
            }
            let s = st[0].event_state();
            if s.intersects(State::UNKNOWN | State::UNAVAILABLE) {
                return Err(Error::Reader(l("de lezer is losgekoppeld", "the reader has been unplugged").into()));
            }
            if s.contains(State::PRESENT) == present {
                return Ok(true);
            }
            if left.is_zero() {
                return Ok(false);
            }
            st[0].sync_current_state();
        }
    }

    pub fn connect(&self, reader: &str) -> Result<PcscCard> {
        let name = CString::new(reader).map_err(|e| Error::Reader(e.to_string()))?;
        let card = self.0.connect(&name, ShareMode::Shared, Protocols::ANY).map_err(err)?;
        let atr = card.get_attribute_owned(pcsc::Attribute::AtrString).map_err(err)?;
        Ok(PcscCard { card, atr })
    }
}

pub struct PcscCard {
    card: pcsc::Card,
    atr: Vec<u8>,
}

impl Transport for PcscCard {
    fn transmit(&mut self, apdu: &[u8]) -> Result<Vec<u8>> {
        let mut buf = [0u8; pcsc::MAX_BUFFER_SIZE];
        self.card.transmit(apdu, &mut buf).map(|r| r.to_vec()).map_err(err)
    }
    fn atr(&self) -> Vec<u8> {
        self.atr.clone()
    }
    fn reset(&mut self) -> Result<()> {
        self.card.reconnect(ShareMode::Shared, Protocols::ANY, Disposition::ResetCard).map_err(err)
    }
}
