// the pack's header and table of contents as bytes, big endian with a length in front of every word

use super::{Answer, Bundled, Choice, Field, FileEntry, Header, Index, Provider, FORMAT_VERSION, HEADER_BYTES, MAGIC, MAX_INDEX_BYTES, NEWEST_INDEX, OLDEST_INDEX, ZLIB_INDEX};
use std::io::{Read, Write};

const MAX_WORD_BYTES: usize = 1024 * 1024;
const BROKEN: &str = "This pack is damaged. Download it again.";

pub(super) fn encode_header(header: &Header) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER_BYTES);
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&FORMAT_VERSION.to_be_bytes());
    out.extend_from_slice(&header.flags.to_be_bytes());
    out.extend_from_slice(&header.api.to_be_bytes());
    out.extend_from_slice(&(header.index_len as u32).to_be_bytes());
    out.extend_from_slice(&header.payload_sha);
    out.extend_from_slice(&header.index_sha);
    out
}

pub(super) fn decode_header(bytes: &[u8]) -> Result<Header, String> {
    if !bytes.starts_with(MAGIC) {
        return Err("That file isn't a .mochypck pack.".into());
    }
    let mut from = Reader(&bytes[4..]);
    let format = from.u16()?;
    if format != FORMAT_VERSION {
        return Err(format!("This pack uses format {format}, which needs a newer Mochy."));
    }
    let (flags, api, index_len) = (from.u16()?, from.u32()?, from.u32()? as usize);
    if index_len == 0 || index_len > MAX_INDEX_BYTES {
        return Err(BROKEN.into());
    }
    let sha = |from: &mut Reader| from.take(32).map(|b| b.try_into().expect("32 bytes were just taken"));
    Ok(Header { flags, api, index_len, payload_sha: sha(&mut from)?, index_sha: sha(&mut from)? })
}

pub(super) fn encode_index(index: &Index) -> Vec<u8> {
    let mut out = Writer(Vec::new());
    // a pack without bundled modules stays on the first version so older phones still read it
    let version = if index.modules.is_empty() { OLDEST_INDEX } else { NEWEST_INDEX };
    out.0.extend_from_slice(&version.to_be_bytes());
    out.word(&index.pack_id);
    out.word(&index.name);
    out.word(&index.version);
    out.i32(index.version_code);
    out.word(&index.description);
    out.word(&index.author);
    out.maybe(&index.source_url);
    out.maybe(&index.min_app_version);
    out.i64(index.built_at_epoch_ms);
    out.i64(index.capabilities as i64);
    out.word(&index.code_path);
    out.word(&index.code_sha256);
    out.list(&index.native_abis, |out, abi| out.word(abi));
    out.maybe(&index.icon_path);
    out.maybe(&index.banner_path);
    out.maybe(&index.signer_sha256);
    out.list(&index.providers, Writer::provider);
    out.list(&index.files, |out, file| {
        out.word(&file.path);
        out.i64(file.size_bytes as i64);
        out.word(&file.sha256);
    });
    if version >= 2 {
        out.list(&index.modules, |out, module| {
            out.word(&module.name);
            out.maybe(&module.zip_path);
            out.maybe(&module.store_post);
            out.maybe(&module.store_item);
            out.maybe(&module.module_id);
            out.0.push(module.selected_by_default as u8);
        });
    }
    let mut zlib = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
    zlib.write_all(&out.0).and_then(|_| zlib.finish()).expect("writing to memory can't fail")
}

pub(super) fn decode_index(bytes: &[u8], flags: u16) -> Result<Index, String> {
    let limit = MAX_INDEX_BYTES * 2;
    let mut plain = Vec::new();
    if flags & ZLIB_INDEX != 0 {
        flate2::read::ZlibDecoder::new(bytes).take(limit as u64 + 1).read_to_end(&mut plain).map_err(|_| BROKEN)?;
        if plain.len() > limit {
            return Err(BROKEN.into());
        }
    } else {
        plain.extend_from_slice(bytes);
    }
    let mut from = Reader(&plain);
    let version = from.u16()?;
    if !(OLDEST_INDEX..=NEWEST_INDEX).contains(&version) {
        return Err("This pack was made for a newer Mochy.".into());
    }
    let mut index = Index {
        pack_id: from.word()?,
        name: from.word()?,
        version: from.word()?,
        version_code: from.u32()? as i32,
        description: from.word()?,
        author: from.word()?,
        source_url: from.maybe()?,
        min_app_version: from.maybe()?,
        built_at_epoch_ms: from.u64()? as i64,
        capabilities: from.u64()?,
        code_path: from.word()?,
        code_sha256: from.word()?,
        native_abis: from.list(256, Reader::word)?,
        icon_path: from.maybe()?,
        banner_path: from.maybe()?,
        signer_sha256: from.maybe()?,
        providers: from.list(512, Reader::provider)?,
        files: from.list(super::MAX_ENTRIES, |from| Ok(FileEntry { path: from.word()?, size_bytes: from.u64()?, sha256: from.word()? }))?,
        modules: Vec::new(),
    };
    if version >= 2 {
        index.modules = from.list(super::MAX_BUNDLED, |from| {
            Ok(Bundled {
                name: from.word()?,
                zip_path: from.maybe()?,
                store_post: from.maybe()?,
                store_item: from.maybe()?,
                module_id: from.maybe()?,
                selected_by_default: from.u8()? != 0,
            })
        })?;
    }
    Ok(index)
}

struct Writer(Vec<u8>);

impl Writer {
    fn i32(&mut self, value: i32) {
        self.0.extend_from_slice(&value.to_be_bytes());
    }

    fn i64(&mut self, value: i64) {
        self.0.extend_from_slice(&value.to_be_bytes());
    }

    fn word(&mut self, word: &str) {
        self.i32(word.len() as i32);
        self.0.extend_from_slice(word.as_bytes());
    }

    fn maybe(&mut self, word: &Option<String>) {
        match word {
            Some(word) => self.word(word),
            None => self.i32(-1),
        }
    }

    fn list<T>(&mut self, items: &[T], mut each: impl FnMut(&mut Self, &T)) {
        self.i32(items.len() as i32);
        for item in items {
            each(self, item);
        }
    }

    fn answers(&mut self, answers: &[Answer]) {
        self.list(answers, |out, answer| {
            out.word(&answer.id);
            out.word(&answer.label);
            out.word(&answer.description);
        });
    }

    fn provider(&mut self, provider: &Provider) {
        self.word(&provider.id);
        self.word(&provider.name);
        self.word(&provider.display_name);
        self.word(&provider.description);
        self.i64(provider.capabilities as i64);
        self.word(&provider.entry_class);
        self.i32(provider.default_priority);
        self.0.push(provider.requires_account as u8 | (provider.is_last_resort as u8) << 1 | (provider.enabled_by_default as u8) << 2);
        for word in [&provider.icon_path, &provider.banner_path, &provider.project_name, &provider.project_url, &provider.website_url] {
            self.maybe(word);
        }
        self.list(&provider.choices, |out, choice| {
            out.word(&choice.id);
            out.word(&choice.label);
            out.answers(&choice.options);
        });
        self.list(&provider.fields, |out, field| {
            for word in [&field.id, &field.label, &field.kind, &field.default_value, &field.hint, &field.description] {
                out.word(word);
            }
            out.answers(&field.options);
        });
    }
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8], String> {
        if count > self.0.len() {
            return Err(BROKEN.into());
        }
        let (taken, rest) = self.0.split_at(count);
        self.0 = rest;
        Ok(taken)
    }

    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }

    fn u16(&mut self) -> Result<u16, String> {
        Ok(u16::from_be_bytes(self.take(2)?.try_into().expect("2 bytes were just taken")))
    }

    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_be_bytes(self.take(4)?.try_into().expect("4 bytes were just taken")))
    }

    fn u64(&mut self) -> Result<u64, String> {
        Ok(u64::from_be_bytes(self.take(8)?.try_into().expect("8 bytes were just taken")))
    }

    fn word(&mut self) -> Result<String, String> {
        self.maybe()?.ok_or_else(|| BROKEN.to_string())
    }

    // a length of minus one means the word was never given
    fn maybe(&mut self) -> Result<Option<String>, String> {
        let len = self.u32()? as i32;
        if len == -1 {
            return Ok(None);
        }
        let len = usize::try_from(len).ok().filter(|len| *len <= MAX_WORD_BYTES).ok_or(BROKEN)?;
        String::from_utf8(self.take(len)?.to_vec()).map(Some).map_err(|_| BROKEN.to_string())
    }

    fn list<T>(&mut self, most: usize, mut each: impl FnMut(&mut Self) -> Result<T, String>) -> Result<Vec<T>, String> {
        let count = self.u32()? as usize;
        if count > most {
            return Err(BROKEN.into());
        }
        (0..count).map(|_| each(self)).collect()
    }

    fn answers(&mut self) -> Result<Vec<Answer>, String> {
        self.list(128, |from| Ok(Answer { id: from.word()?, label: from.word()?, description: from.word()? }))
    }

    fn provider(&mut self) -> Result<Provider, String> {
        let mut provider = Provider {
            id: self.word()?,
            name: self.word()?,
            display_name: self.word()?,
            description: self.word()?,
            capabilities: self.u64()?,
            entry_class: self.word()?,
            default_priority: self.u32()? as i32,
            ..Provider::default()
        };
        let flags = self.u8()?;
        provider.requires_account = flags & 1 != 0;
        provider.is_last_resort = flags & 2 != 0;
        provider.enabled_by_default = flags & 4 != 0;
        provider.icon_path = self.maybe()?;
        provider.banner_path = self.maybe()?;
        provider.project_name = self.maybe()?;
        provider.project_url = self.maybe()?;
        provider.website_url = self.maybe()?;
        provider.choices = self.list(64, |from| Ok(Choice { id: from.word()?, label: from.word()?, options: from.answers()? }))?;
        provider.fields = self.list(128, |from| {
            Ok(Field {
                id: from.word()?,
                label: from.word()?,
                kind: from.word()?,
                default_value: from.word()?,
                hint: from.word()?,
                description: from.word()?,
                options: from.answers()?,
            })
        })?;
        Ok(provider)
    }
}
