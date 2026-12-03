use super::{lock, Volume, VOLUMES};
use crate::config::{FormatOptions, Layout, NameEncoding};
use crate::error::{Error, Result};
use crate::fs::inode::FileKind;
use crate::fs::Creator;
use crate::fs::{Attr, SetAttr};
use crate::links::{records::Role, Link};
use serde::de::{DeserializeOwned, Error as _};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::str::FromStr;

#[derive(Clone, Copy)]
struct Decimal<T>(T);

impl<'de, T: FromStr> Deserialize<'de> for Decimal<T>
where
    T::Err: std::fmt::Display,
{
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        value.parse().map(Self).map_err(D::Error::custom)
    }
}

type U64 = Decimal<u64>;
type I64 = Decimal<i64>;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Format {
    path: Option<String>,
    size: U64,
    #[serde(default)]
    label: String,
    block_size: Option<u32>,
    layout: Option<String>,
    name_encoding: Option<String>,
    journal_blocks: Option<U64>,
    uid: Option<u32>,
    gid: Option<u32>,
}

#[derive(Deserialize)]
struct Open {
    path: Option<String>,
    #[serde(default)]
    writable: bool,
    #[serde(default)]
    overrides: BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct Inode {
    ino: U64,
}

#[derive(Deserialize)]
struct Entry {
    parent: U64,
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Rename {
    #[serde(flatten)]
    entry: Entry,
    new_parent: U64,
    new_name: String,
}

#[derive(Deserialize)]
struct Create {
    #[serde(flatten)]
    entry: Entry,
    mode: u16,
}

#[derive(Deserialize)]
struct Change {
    ino: U64,
    size: Option<U64>,
    mode: Option<u16>,
    atime: Option<I64>,
    mtime: Option<I64>,
}

#[derive(Deserialize)]
struct Read {
    ino: U64,
    offset: U64,
    len: u32,
}

#[derive(Deserialize)]
struct Write {
    ino: U64,
    offset: U64,
}

#[derive(Deserialize)]
struct Directory {
    ino: U64,
    cookie: U64,
    limit: u32,
}

#[derive(Deserialize)]
struct Index {
    index: U64,
}

#[derive(Deserialize)]
struct Ends {
    source: U64,
    target: U64,
}

#[derive(Deserialize)]
struct Update {
    index: U64,
    #[serde(flatten)]
    ends: Ends,
}

#[derive(Deserialize)]
struct Query {
    index: Option<U64>,
    source: Option<U64>,
    target: Option<U64>,
}

#[derive(Deserialize)]
struct LinkPage {
    #[serde(flatten)]
    query: Query,
    after: U64,
    limit: u32,
}

fn request<T: DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    serde_json::from_slice(bytes).map_err(|error| Error::invalid(error.to_string()))
}

const fn kind(kind: FileKind) -> &'static str {
    match kind {
        FileKind::File => "file",
        FileKind::Dir => "directory",
        FileKind::Symlink => "symlink",
    }
}

fn attr(attr: Attr) -> Value {
    json!({
        "ino": attr.ino.to_string(), "kind": kind(attr.kind), "size": attr.size.to_string(),
        "mode": attr.perm, "atime": attr.atime.to_string(), "mtime": attr.mtime.to_string(),
        "ctime": attr.ctime.to_string()
    })
}

fn link(link: Link) -> Value {
    json!({
        "index": link.index.to_string(), "source": link.source.to_string(),
        "target": link.target.to_string()
    })
}

fn format(args: &Format) -> Result<Volume> {
    let defaults = FormatOptions::default();
    let options = FormatOptions {
        block_size: args.block_size.unwrap_or(defaults.block_size),
        layout: args
            .layout
            .as_deref()
            .map(Layout::parse)
            .transpose()?
            .unwrap_or(defaults.layout),
        name_encoding: args
            .name_encoding
            .as_deref()
            .map(NameEncoding::parse)
            .transpose()?
            .unwrap_or(defaults.name_encoding),
        journal_blocks: args.journal_blocks.map(|value| value.0),
        root_owner: (args.uid.unwrap_or(0), args.gid.unwrap_or(0)),
    };
    Volume::validate_format(args.size.0, &options)?;
    Volume::format(
        super::Device::create(args.path.as_deref(), args.size.0)?,
        &options,
        &args.label,
    )
}

fn open(args: Open, data: &[u8]) -> Result<Volume> {
    let device = super::Device::open(args.path.as_deref(), args.writable, data)?;
    Volume::open(
        device,
        args.writable,
        &args.overrides.into_iter().collect::<Vec<_>>(),
    )
}

impl Query {
    fn matches(&self, link: &Link) -> bool {
        self.index.is_none_or(|value| value.0 == link.index)
            && self.source.is_none_or(|value| value.0 == link.source)
            && self.target.is_none_or(|value| value.0 == link.target)
    }

    fn single(&self, volume: &Volume) -> Option<Link> {
        let links = volume.links();
        let index = match self.index {
            Some(index) => index.0,
            None => links.search(self.source?.0, self.target?.0)?,
        };
        links.get(index).ok().filter(|link| self.matches(link))
    }

    fn count(&self, volume: &Volume) -> u64 {
        let links = volume.links();
        match (self.index, self.source, self.target) {
            (Some(_), _, _) | (None, Some(_), Some(_)) => u64::from(self.single(volume).is_some()),
            (None, Some(source), None) => links.count_role(Role::Source, source.0),
            (None, None, Some(target)) => links.count_role(Role::Target, target.0),
            (None, None, None) => links.count(),
        }
    }
}

fn page_limit(limit: u32) -> Result<usize> {
    if (1..=4096).contains(&limit) {
        Ok(limit as usize)
    } else {
        Err(Error::invalid("page limit must be in 1..=4096"))
    }
}

fn directory(volume: &Volume, args: &Directory) -> Result<Value> {
    let limit = page_limit(args.limit)?;
    let entries = volume.readdir(args.ino.0)?;
    let start = usize::try_from(args.cookie.0)
        .unwrap_or(usize::MAX)
        .min(entries.len());
    let end = (start + limit).min(entries.len());
    let page: Vec<_> = entries[start..end].iter().map(|entry| {
        json!({"ino": entry.ino.to_string(), "kind": kind(entry.kind), "name": entry.name})
    }).collect();
    Ok(json!({
        "entries": page,
        "nextCookie": (end < entries.len()).then(|| end.to_string())
    }))
}

fn link_page(volume: &Volume, args: &LinkPage) -> Result<Value> {
    let limit = page_limit(args.limit)?;
    let after = args.after.0;
    let mut matches: Box<dyn Iterator<Item = Link>> = if args.query.index.is_some()
        || (args.query.source.is_some() && args.query.target.is_some())
    {
        Box::new(
            args.query
                .single(volume)
                .filter(|link| link.index > after)
                .into_iter(),
        )
    } else {
        let links = volume.links();
        Box::new(
            (after.saturating_add(1)..=links.allocated())
                .filter_map(|index| links.get(index).ok())
                .filter(|link| args.query.matches(link)),
        )
    };
    let page: Vec<_> = matches.by_ref().take(limit).collect();
    let next = if matches.next().is_some() {
        page.last().map(|link| link.index.to_string())
    } else {
        None
    };
    Ok(json!({"entries": page.into_iter().map(link).collect::<Vec<_>>(), "nextCookie": next}))
}

pub(super) fn call(op: u32, handle: u32, args: &[u8], data: &[u8]) -> Result<Vec<u8>> {
    let volume = match op {
        1 => format(&request(args)?)?,
        2 => open(request(args)?, data)?,
        _ => {
            let mut volumes = lock(&VOLUMES)?;
            return match op {
                3 | 23 => {
                    if op == 3 {
                        let volume = volumes.get(handle)?;
                        if volume.is_writable() {
                            volume.commit()?;
                        }
                    }
                    volumes.remove(handle);
                    Ok(Vec::new())
                }
                _ => operate(volumes.get(handle)?, op, args, data),
            };
        }
    };
    let handle = lock(&VOLUMES)?.insert(volume)?;
    Ok(handle.to_string().into_bytes())
}

fn operate(volume: &mut Volume, op: u32, args: &[u8], data: &[u8]) -> Result<Vec<u8>> {
    let value = match op {
        4 => {
            if volume.is_writable() {
                volume.commit()?;
            }
            return Ok(Vec::new());
        }
        5 => {
            let stats = volume.statfs();
            json!({
                "blockSize": stats.block_size, "blocks": stats.blocks.to_string(),
                "free": stats.free.to_string(), "largestFree": stats.largest_free.to_string(),
                "files": stats.files.to_string(), "links": stats.links.to_string()
            })
        }
        6 => return volume.device().image(),
        7 => {
            let entry: Entry = request(args)?;
            json!(volume.lookup(entry.parent.0, &entry.name)?.ino.to_string())
        }
        8 => attr(volume.getattr(request::<Inode>(args)?.ino.0)?),
        9 => {
            let change: Change = request(args)?;
            attr(volume.setattr(
                change.ino.0,
                SetAttr {
                    size: change.size.map(|value| value.0),
                    perm: change.mode,
                    atime: change.atime.map(|value| value.0),
                    mtime: change.mtime.map(|value| value.0),
                    ..SetAttr::default()
                },
            )?)
        }
        10 | 11 => {
            let Create { entry, mode } = request(args)?;
            let create = if op == 10 {
                Volume::mkdir
            } else {
                Volume::create
            };
            json!(create(
                volume,
                entry.parent.0,
                &entry.name,
                mode,
                Creator::default()
            )?
            .ino
            .to_string())
        }
        12 => {
            let read: Read = request(args)?;
            return volume.read(read.ino.0, read.offset.0, read.len as usize);
        }
        13 => {
            let write: Write = request(args)?;
            json!(volume.write(write.ino.0, write.offset.0, data)?.to_string())
        }
        14 => directory(volume, &request(args)?)?,
        15 => {
            let Rename {
                entry,
                new_parent,
                new_name,
            } = request(args)?;
            volume.rename(entry.parent.0, &entry.name, new_parent.0, &new_name, false)?;
            return Ok(Vec::new());
        }
        16 | 17 => {
            let entry: Entry = request(args)?;
            let remove = if op == 16 {
                Volume::unlink
            } else {
                Volume::rmdir
            };
            remove(volume, entry.parent.0, &entry.name)?;
            return Ok(Vec::new());
        }
        18 => {
            let ends: Ends = request(args)?;
            json!(volume
                .create_link(ends.source.0, ends.target.0)?
                .to_string())
        }
        19 => {
            let Update { index, ends } = request(args)?;
            volume.update_link(index.0, ends.source.0, ends.target.0)?;
            return Ok(Vec::new());
        }
        20 => {
            volume.delete_link(request::<Index>(args)?.index.0)?;
            return Ok(Vec::new());
        }
        21 => link(volume.links().get(request::<Index>(args)?.index.0)?),
        22 => json!(request::<Query>(args)?.count(volume).to_string()),
        24 => link_page(volume, &request(args)?)?,
        _ => return Err(Error::invalid("unknown ABI operation")),
    };
    Ok(value.to_string().into_bytes())
}
