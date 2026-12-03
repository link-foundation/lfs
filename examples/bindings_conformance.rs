//! Rust participant in the shared bindings conformance test.
use links_fs::config::{FormatOptions, Layout, NameEncoding};
use links_fs::device::{BlockDevice, FileDevice, MemDevice};
use links_fs::error::Error;
use links_fs::fs::inode::FileKind;
use links_fs::fs::{Creator, Fs, SetAttr, ROOT_INO};
use serde_json::Value;

struct Case(Value);

impl Case {
    fn text(&self, key: &str) -> &str {
        self.0[key].as_str().unwrap()
    }

    fn number(&self, key: &str) -> u64 {
        self.0[key].as_u64().unwrap()
    }

    fn payload(&self) -> Vec<u8> {
        self.0["payload"]
            .as_array()
            .unwrap()
            .iter()
            .map(|value| u8::try_from(value.as_u64().unwrap()).unwrap())
            .collect()
    }

    fn options(&self) -> FormatOptions {
        FormatOptions {
            block_size: u32::try_from(self.number("blockSize")).unwrap(),
            layout: Layout::parse(self.text("layout")).unwrap(),
            name_encoding: NameEncoding::parse(self.text("nameEncoding")).unwrap(),
            ..FormatOptions::default()
        }
    }

    fn write(&self, volume: &mut Fs<impl BlockDevice>) {
        assert_eq!(
            u64::from(volume.statfs().block_size),
            self.number("blockSize")
        );
        let creator = Creator::default();
        let dir = volume
            .mkdir(ROOT_INO, self.text("dir"), 0o755, creator)
            .unwrap()
            .ino;
        volume
            .mkdir(ROOT_INO, self.text("extra"), 0o755, creator)
            .unwrap();
        volume.rmdir(ROOT_INO, self.text("extra")).unwrap();
        let ino = volume
            .create(dir, self.text("file"), 0o644, creator)
            .unwrap()
            .ino;
        assert!(matches!(
            volume.create(dir, self.text("file"), 0o644, creator),
            Err(Error::Exists)
        ));
        let payload = self.payload();
        assert_eq!(
            volume.write(ino, self.number("offset"), &payload).unwrap(),
            payload.len()
        );
        volume
            .setattr(
                ino,
                SetAttr {
                    perm: Some(u16::try_from(self.number("fileMode")).unwrap()),
                    atime: Some(self.text("atime").parse().unwrap()),
                    mtime: Some(self.text("mtime").parse().unwrap()),
                    ..SetAttr::default()
                },
            )
            .unwrap();
        volume
            .rename(dir, self.text("file"), dir, self.text("renamed"), false)
            .unwrap();
        let extra = volume
            .create(dir, self.text("extra"), 0o644, creator)
            .unwrap()
            .ino;
        assert!(matches!(
            volume.rmdir(ROOT_INO, self.text("dir")),
            Err(Error::NotEmpty)
        ));
        assert_eq!(volume.readdir(dir).unwrap().len(), 2);
        let changes = SetAttr {
            size: Some(9),
            ..SetAttr::default()
        };
        assert_eq!(volume.setattr(extra, changes).unwrap().size, 9);
        volume.unlink(dir, self.text("extra")).unwrap();
        let end = self.text("endpoint").parse().unwrap();
        let temp = self.text("temporaryEndpoint").parse().unwrap();
        let link = volume.create_link(0, temp).unwrap();
        volume.update_link(link, 0, end).unwrap();
        assert_eq!(volume.links().get(link).unwrap().target, end);
        let deleted = volume.create_link(temp, end).unwrap();
        volume.delete_link(deleted).unwrap();
        assert!(matches!(volume.links().get(deleted), Err(Error::NotFound)));
        volume.commit().unwrap();
    }

    fn read(&self, volume: &mut Fs<impl BlockDevice>) {
        let dir = volume.lookup(ROOT_INO, self.text("dir")).unwrap();
        assert_eq!(dir.kind, FileKind::Dir);
        let file = volume.lookup(dir.ino, self.text("renamed")).unwrap();
        let attr = volume.getattr(file.ino).unwrap();
        assert_eq!(attr.kind, FileKind::File);
        assert_eq!(u64::from(attr.perm), self.number("fileMode"));
        assert_eq!(attr.atime, self.text("atime").parse::<i64>().unwrap());
        assert_eq!(attr.mtime, self.text("mtime").parse::<i64>().unwrap());
        let mut bytes = vec![0; self.number("offset") as usize];
        bytes.extend(self.payload());
        assert_eq!(attr.size, bytes.len() as u64);
        assert_eq!(volume.read(file.ino, 0, 1024).unwrap(), bytes);
        assert_eq!(volume.read(file.ino, 900, 12).unwrap(), Vec::<u8>::new());
        assert_eq!(
            volume.readdir(dir.ino).unwrap()[0].name,
            self.text("renamed")
        );
        assert!(matches!(
            volume.lookup(dir.ino, self.text("extra")),
            Err(Error::NotFound)
        ));
        assert!(matches!(
            volume.write(file.ino, 0, b"x"),
            Err(Error::ReadOnly)
        ));
        let end = self.text("endpoint").parse().unwrap();
        let links = volume.query_links(Some(0), Some(end));
        assert_eq!(links.len(), 1);
        assert_eq!(volume.links().get(links[0].index).unwrap().target, end);
        assert_eq!(volume.check(), Vec::<String>::new());
    }
}

fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let fixture = Case(serde_json::from_slice(&std::fs::read(&args[0]).unwrap()).unwrap());
    let path = &args[2];
    match args[1].as_str() {
        "write" => {
            let device = FileDevice::create(path, fixture.number("size")).unwrap();
            assert!(matches!(FileDevice::open(path, true), Err(Error::Busy(_))));
            let mut file = Fs::format(device, &fixture.options(), fixture.text("label")).unwrap();
            fixture.write(&mut file);
            file.close().unwrap();
            let device = MemDevice::new(fixture.number("size"));
            let mut memory = Fs::format(device, &fixture.options(), fixture.text("label")).unwrap();
            fixture.write(&mut memory);
            std::fs::write(&args[3], memory.close().unwrap().as_bytes()).unwrap();
        }
        "read" => {
            let mut volume = Fs::open(FileDevice::open(path, false).unwrap(), false, &[]).unwrap();
            fixture.read(&mut volume);
            volume.close().unwrap();
        }
        _ => panic!("expected write or read"),
    }
}
