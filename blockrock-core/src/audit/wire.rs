use ed25519_dalek::Signature;

use crate::{block::Block, transaction::Transaction};

use super::{ErrorCode, MAGIC, MAX_EXPORT_BYTES, VERSION};

pub(super) struct Reader<'a> {
    remaining: &'a [u8],
}

impl<'a> Reader<'a> {
    pub(super) fn new(bytes: &'a [u8]) -> Self {
        Self { remaining: bytes }
    }

    fn take(&mut self, length: usize) -> Result<&'a [u8], ErrorCode> {
        let (field, rest) = self
            .remaining
            .split_at_checked(length)
            .ok_or(ErrorCode::Truncated)?;
        self.remaining = rest;
        Ok(field)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], ErrorCode> {
        let mut bytes = [0; N];
        bytes.copy_from_slice(self.take(N)?);
        Ok(bytes)
    }

    fn u32(&mut self) -> Result<u32, ErrorCode> {
        Ok(u32::from_le_bytes(self.array()?))
    }

    fn u64(&mut self) -> Result<u64, ErrorCode> {
        Ok(u64::from_le_bytes(self.array()?))
    }

    fn sized(&mut self) -> Result<&'a [u8], ErrorCode> {
        let length = self.u32()?;
        if length > MAX_EXPORT_BYTES as u32 {
            return Err(ErrorCode::LengthLimit);
        }
        self.take(length as usize)
    }

    fn string(&mut self) -> Result<String, ErrorCode> {
        let text = std::str::from_utf8(self.sized()?).map_err(|_| ErrorCode::Utf8)?;
        Ok(text.to_owned())
    }

    fn option<T>(
        &mut self,
        read_value: impl FnOnce(&mut Self) -> Result<T, ErrorCode>,
    ) -> Result<Option<T>, ErrorCode> {
        match self.array::<1>()?[0] {
            0 => Ok(None),
            1 => read_value(self).map(Some),
            _ => Err(ErrorCode::OptionTag),
        }
    }

    fn signature(&mut self) -> Result<Signature, ErrorCode> {
        Ok(Signature::from_bytes(&self.array()?))
    }

    pub(super) fn finish(self, error: ErrorCode) -> Result<(), ErrorCode> {
        if self.remaining.is_empty() {
            Ok(())
        } else {
            Err(error)
        }
    }

    pub(super) fn header(&mut self) -> Result<u32, ErrorCode> {
        if self.take(MAGIC.len())? != MAGIC {
            return Err(ErrorCode::Magic);
        }
        if u16::from_le_bytes(self.array()?) != VERSION {
            return Err(ErrorCode::Version);
        }
        self.u32()
    }

    pub(super) fn block(&mut self) -> Result<Block, ErrorCode> {
        let mut record = Self::new(self.sized()?);
        let index = record.u32()?;
        let timestamp = record.u64()?;
        let count = record.u32()?;
        // Grow only for transactions that are actually present in the record.
        let mut transactions = Vec::new();
        for _ in 0..count {
            transactions.push(record.transaction()?);
        }
        let block = Block {
            index,
            timestamp,
            transactions,
            authority: record.string()?,
            previous_hash: record.string()?,
            hash: record.string()?,
            authority_signature: record.option(Self::signature)?,
        };
        record.finish(ErrorCode::RecordTrailing)?;
        Ok(block)
    }

    fn transaction(&mut self) -> Result<Transaction, ErrorCode> {
        let mut record = Self::new(self.sized()?);
        let transaction = Transaction {
            id: record.string()?,
            sender: record.string()?,
            receiver: record.string()?,
            amount: record.u64()?,
            nonce: record.u64()?,
            payload: record.option(Self::string)?,
            signature: record.option(Self::signature)?,
        };
        record.finish(ErrorCode::RecordTrailing)?;
        Ok(transaction)
    }
}

pub(super) struct Writer {
    bytes: Vec<u8>,
}

impl Writer {
    pub(super) fn new() -> Self {
        Self { bytes: Vec::new() }
    }

    pub(super) fn finish(self) -> Vec<u8> {
        self.bytes
    }

    fn write(&mut self, bytes: &[u8]) -> Result<(), ErrorCode> {
        if bytes.len() > MAX_EXPORT_BYTES - self.bytes.len() {
            return Err(ErrorCode::ExportLimit);
        }
        self.bytes.extend_from_slice(bytes);
        Ok(())
    }

    fn u32(&mut self, value: u32) -> Result<(), ErrorCode> {
        self.write(&value.to_le_bytes())
    }

    fn length(&mut self, length: usize) -> Result<(), ErrorCode> {
        self.u32(u32::try_from(length).map_err(|_| ErrorCode::ExportLimit)?)
    }

    fn string(&mut self, value: &str) -> Result<(), ErrorCode> {
        self.length(value.len())?;
        self.write(value.as_bytes())
    }

    fn option<T>(
        &mut self,
        value: Option<T>,
        write_value: impl FnOnce(&mut Self, T) -> Result<(), ErrorCode>,
    ) -> Result<(), ErrorCode> {
        match value {
            Some(value) => {
                self.write(&[1])?;
                write_value(self, value)
            }
            None => self.write(&[0]),
        }
    }

    fn signature(&mut self, value: &Signature) -> Result<(), ErrorCode> {
        self.write(&value.to_bytes())
    }

    fn record(
        &mut self,
        write_fields: impl FnOnce(&mut Self) -> Result<(), ErrorCode>,
    ) -> Result<(), ErrorCode> {
        let prefix = self.bytes.len();
        self.u32(0)?;
        let start = self.bytes.len();
        write_fields(self)?;
        // All successful writes keep the entire export below u32::MAX.
        let length = (self.bytes.len() - start) as u32;
        self.bytes[prefix..start].copy_from_slice(&length.to_le_bytes());
        Ok(())
    }

    pub(super) fn header(&mut self, count: u32) -> Result<(), ErrorCode> {
        self.write(MAGIC)?;
        self.write(&VERSION.to_le_bytes())?;
        self.u32(count)
    }

    pub(super) fn block(&mut self, block: &Block) -> Result<(), ErrorCode> {
        self.record(|writer| {
            writer.u32(block.index)?;
            writer.write(&block.timestamp.to_le_bytes())?;
            writer.length(block.transactions.len())?;
            for transaction in &block.transactions {
                writer.transaction(transaction)?;
            }
            writer.string(&block.authority)?;
            writer.string(&block.previous_hash)?;
            writer.string(&block.hash)?;
            writer.option(block.authority_signature.as_ref(), Self::signature)
        })
    }

    fn transaction(&mut self, transaction: &Transaction) -> Result<(), ErrorCode> {
        self.record(|writer| {
            writer.string(&transaction.id)?;
            writer.string(&transaction.sender)?;
            writer.string(&transaction.receiver)?;
            writer.write(&transaction.amount.to_le_bytes())?;
            writer.write(&transaction.nonce.to_le_bytes())?;
            writer.option(transaction.payload.as_deref(), Self::string)?;
            writer.option(transaction.signature.as_ref(), Self::signature)
        })
    }
}
