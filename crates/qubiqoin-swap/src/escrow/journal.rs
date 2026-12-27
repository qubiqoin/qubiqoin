//! Local devnet/regtest outpoint reservations. Never stores keys, scripts,
//! signed packets, transaction bytes or a reusable "funded" flag.
use super::{OrderStatus, Report, State, assess};
use crate::{
    Deposits, Error, Result,
    v3::{Agreement, BuyerClaim, NetworkPair, View},
};
use qubiqoin_core::{
    Hash32,
    codec::{Reader, Writer},
};
use qubiqoin_crypto::hash::blake3;
use qubiqoin_wallet_core::file;
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
};

const LOCK: &str = "v3-devnet-regtest.lock";
const DATA: &str = "v3-devnet-regtest.reservations";
const MAGIC: &[u8] = b"QBQ/V3/devnet+regtest/reservations/v1";
const LIMIT: usize = 4096;
const ROW: usize = 32 + 36 + 36;
const MAX: usize = MAGIC.len() + 4 + LIMIT * ROW + 32;
const INVALID: Error = Error::State("invalid V3 reservation journal");
fn io(_: std::io::Error) -> Error {
    Error::State("V3 reservation journal unavailable")
}

/// Historical uniqueness record only. A spend, refund, cancellation, expiry
/// or reorg never makes these outpoints eligible for a different order.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Reservation {
    pub order_id: Hash32,
    pub deposits: Deposits,
}

/// One trusted, private local directory per lab market, shared by **all**
/// writers. Requires OS file locks and atomic same-directory replacement.
/// Use local storage outside cloud sync. The checksum detects corruption.
/// A restored older copy can evade detection. Never replace a missing or
/// damaged journal with an empty one. Stop admission and reconcile
/// the original journal. The fixed limit is 4096 lifetime records.
pub struct ReservationJournal {
    dir: PathBuf,
}

impl ReservationJournal {
    /// One-time initialization in an existing directory. Refuses overwrite.
    pub fn create(directory: impl AsRef<Path>) -> Result<Self> {
        let dir = directory.as_ref().canonicalize().map_err(io)?;
        let journal = Self { dir };
        file::write_new(&journal.dir.join(LOCK), &[])?;
        let _lock = journal.lock()?;
        file::write_new(&journal.dir.join(DATA), &encode(&[])?)?;
        journal.sync_dir()?;
        Ok(journal)
    }

    /// Open an existing journal. Every transaction reloads under the same
    /// stable lock file, independent of the replaced data file's identity.
    pub fn open(directory: impl AsRef<Path>) -> Result<Self> {
        let dir = directory.as_ref().canonicalize().map_err(io)?;
        let journal = Self { dir };
        journal.reservations()?;
        Ok(journal)
    }

    /// Inspect history after restart or an interrupted commit. Retained
    /// entries alone give no information about current collateral.
    pub fn reservations(&self) -> Result<Vec<Reservation>> {
        let _lock = self.lock()?;
        self.load()
    }

    /// Reserve a single authenticated order ID, exactly once. The callback
    /// runs under the exclusive lock. Obtain a **new** locally validated
    /// snapshot and authenticated order status there, including cancellation
    /// and the signed expiry. Do not re-enter this journal in the callback.
    /// Recheck both chains before each action, even after a successful call.
    /// On an ambiguous failure inspect the journal before proceeding.
    pub fn reserve<V: View>(
        &self,
        order_id: Hash32,
        agreement: &Agreement,
        ids: &Deposits,
        claim: &BuyerClaim,
        observe: impl FnOnce() -> Result<(OrderStatus, V)>,
    ) -> Result<Report> {
        self.transaction(order_id, ids, |others| {
            let (status, view) = observe()?;
            let report = assess(
                &view,
                NetworkPair::DevnetRegtest,
                agreement,
                ids,
                Some(claim),
                status,
                others,
            )?;
            if report.state != State::BothLocked {
                return Err(Error::State("V3 deposits are not eligible for reservation"));
            }
            Ok(report)
        })
    }

    fn transaction<T>(
        &self,
        order_id: Hash32,
        ids: &Deposits,
        verify: impl FnOnce(&[Deposits]) -> Result<T>,
    ) -> Result<T> {
        let _lock = self.lock()?;
        let mut rows = self.load()?;
        if rows.len() >= LIMIT {
            return Err(Error::State("V3 reservation journal full"));
        }
        let q = ids.qbq_point()?;
        let b = ids.btc_point()?;
        if order_id == [0; 32] || q.index != 0 || b.vout == u32::MAX {
            return Err(INVALID);
        }
        for row in &rows {
            if row.order_id == order_id
                || row.deposits.qbq_point()? == q
                || row.deposits.btc_point()? == b
            {
                return Err(Error::Funding("order or deposit already reserved"));
            }
        }
        let others: Vec<_> = rows.iter().map(|r| r.deposits.clone()).collect();
        let result = verify(&others)?;
        rows.push(Reservation {
            order_id,
            deposits: ids.clone(),
        });
        file::write_atomic(&self.dir.join(DATA), &encode(&rows)?)?;
        self.sync_dir()?;
        Ok(result)
    }

    fn sync_dir(&self) -> Result<()> {
        #[cfg(unix)]
        File::open(&self.dir)
            .and_then(|dir| dir.sync_all())
            .map_err(io)?;
        Ok(())
    }

    fn private_file(&self, name: &str) -> Result<PathBuf> {
        let path = self.dir.join(name);
        if !fs::symlink_metadata(&path).map_err(io)?.is_file() || !file::is_owner_only(&path) {
            return Err(INVALID);
        }
        Ok(path)
    }

    fn lock(&self) -> Result<File> {
        let guard = File::options()
            .read(true)
            .write(true)
            .open(self.private_file(LOCK)?)
            .map_err(io)?;
        guard.lock().map_err(io)?;
        Ok(guard)
    }

    fn load(&self) -> Result<Vec<Reservation>> {
        let mut bytes = Vec::new();
        File::open(self.private_file(DATA)?)
            .map_err(io)?
            .take(MAX as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(io)?;
        decode(&bytes)
    }
}

fn encode(rows: &[Reservation]) -> Result<Vec<u8>> {
    let mut w = Writer::with_capacity(MAGIC.len() + 4 + rows.len() * ROW + 32);
    w.raw(MAGIC).u32(rows.len() as u32);
    for row in rows {
        let d = &row.deposits;
        w.raw(&row.order_id)
            .raw(&d.qbq_point()?.txid)
            .u32(d.qbq_index)
            .raw(&crate::nonzero_hex(&d.btc_txid)?)
            .u32(d.btc_index);
    }
    let digest = blake3(&w.0);
    w.raw(&digest);
    Ok(w.0)
}

fn decode(bytes: &[u8]) -> Result<Vec<Reservation>> {
    if !(MAGIC.len() + 4 + 32..=MAX).contains(&bytes.len()) {
        return Err(INVALID);
    }
    let (payload, checksum) = bytes.split_at(bytes.len() - 32);
    if !payload.starts_with(MAGIC) || checksum != blake3(payload) {
        return Err(INVALID);
    }
    let mut r = Reader::new(&payload[MAGIC.len()..]);
    let bad = |_| INVALID;
    let count = r.u32().map_err(bad)? as usize;
    if count > LIMIT || r.remaining() != count * ROW {
        return Err(INVALID);
    }
    let mut orders = BTreeSet::new();
    let mut qbq = BTreeSet::new();
    let mut btc = BTreeSet::new();
    let mut rows = Vec::with_capacity(count);
    for _ in 0..count {
        let order_id = r.array::<32>().map_err(bad)?;
        let q = r.array::<32>().map_err(bad)?;
        let qbq_index = r.u32().map_err(bad)?;
        let b = r.array::<32>().map_err(bad)?;
        let btc_index = r.u32().map_err(bad)?;
        if [order_id, q, b].contains(&[0; 32])
            || qbq_index != 0
            || btc_index == u32::MAX
            || !orders.insert(order_id)
            || !qbq.insert(q)
            || !btc.insert((b, btc_index))
        {
            return Err(INVALID);
        }
        rows.push(Reservation {
            order_id,
            deposits: Deposits {
                qbq_txid: hex::encode(q),
                qbq_index,
                btc_txid: hex::encode(b),
                btc_index,
            },
        });
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Barrier};

    fn pair(n: u8) -> Deposits {
        Deposits {
            qbq_txid: hex::encode([n; 32]),
            qbq_index: 0,
            btc_txid: hex::encode([n + 1; 32]),
            btc_index: 1,
        }
    }

    #[test]
    fn independent_handles_serialize_and_never_reuse_either_leg() {
        let dir = tempfile::tempdir().unwrap();
        let journal = ReservationJournal::create(dir.path()).unwrap();
        let start = Arc::new(Barrier::new(6));
        let mut handles = vec![];
        for n in 1..=6 {
            let opened = ReservationJournal::open(dir.path()).unwrap();
            let start = start.clone();
            handles.push(std::thread::spawn(move || {
                start.wait();
                opened.transaction([n; 32], &pair(9), |_| Ok(())).is_ok()
            }));
        }
        let winners = handles
            .into_iter()
            .map(|t| t.join().unwrap())
            .filter(|won| *won)
            .count();
        assert_eq!(winners, 1);
        let rows = journal.reservations().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].deposits, pair(9));
        let resumed = ReservationJournal::open(dir.path()).unwrap();
        let q = Deposits {
            qbq_txid: pair(9).qbq_txid,
            ..pair(12)
        };
        let b = Deposits {
            btc_txid: pair(9).btc_txid,
            ..pair(12)
        };
        for (id, points) in [([7; 32], q), ([8; 32], b), (rows[0].order_id, pair(12))] {
            assert!(resumed.transaction(id, &points, |_| Ok(())).is_err());
        }
        resumed
            .transaction([10; 32], &pair(12), |others| {
                assert_eq!(others, &[pair(9)]);
                Ok(())
            })
            .unwrap();
        assert_eq!(journal.reservations().unwrap().len(), 2);
    }

    #[test]
    fn aborted_verification_and_damaged_journals_never_reset_records() {
        let dir = tempfile::tempdir().unwrap();
        let journal = ReservationJournal::create(dir.path()).unwrap();
        journal.transaction([1; 32], &pair(1), |_| Ok(())).unwrap();
        let path = dir.path().join(DATA);
        let committed = fs::read(&path).unwrap();
        assert!(
            journal
                .transaction::<()>([2; 32], &pair(2), |_| Err(INVALID))
                .is_err()
        );
        assert!(ReservationJournal::create(dir.path()).is_err());
        assert_eq!(fs::read(&path).unwrap(), committed);
        let mut corrupted = committed.clone();
        corrupted[MAGIC.len() + 6] ^= 1;
        let entry = journal.reservations().unwrap().remove(0);
        let duplicate = encode(&[entry.clone(), entry]).unwrap();
        for bytes in [
            vec![],
            committed[..40].to_vec(),
            corrupted,
            duplicate,
            vec![0; MAX + 1],
        ] {
            file::write_atomic(&path, &bytes).unwrap();
            assert!(ReservationJournal::open(dir.path()).is_err());
            assert!(journal.transaction([3; 32], &pair(3), |_| Ok(())).is_err());
        }
        fs::remove_file(path).unwrap();
        assert!(ReservationJournal::open(dir.path()).is_err());
        assert!(ReservationJournal::create(dir.path()).is_err());
    }
}
