mod metadata;

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub use metadata::Metadata;

const BATCH_SIZE: usize = 8;

pub struct Entry {
    pub path: PathBuf,
    pub depth: u32,
    pub folder: bool,
    pub metadata: Option<Metadata>,
}

struct Child {
    name: String,
    folder: bool,
}

struct Directory {
    path: PathBuf,
    children: std::vec::IntoIter<Child>,
}

pub struct Scanner {
    root: PathBuf,
    extensions: HashSet<String>,
    stack: Vec<Directory>,
    real_root: Option<PathBuf>,
}

impl Scanner {
    pub fn new(root: PathBuf, extensions: Vec<String>) -> Self {
        Self {
            root,
            extensions: extensions.into_iter().collect(),
            stack: Vec::new(),
            real_root: None,
        }
    }

    fn children(&self, dir: &Path) -> io::Result<std::vec::IntoIter<Child>> {
        let mut children = Vec::new();
        for item in fs::read_dir(dir)? {
            let item = item?;
            let kind = item.file_type()?;
            if !kind.is_dir() && !kind.is_file() {
                continue;
            }
            // Windows 目录联接也不能跟随，否则可能越出根目录或形成环。
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if item.metadata()?.file_attributes() & 0x400 != 0 {
                    continue;
                }
            }
            let Ok(name) = item.file_name().into_string() else {
                continue;
            };
            if kind.is_file() {
                let Some((stem, _)) = name.rsplit_once('.') else {
                    continue;
                };
                if stem.is_empty()
                    || !self
                        .extensions
                        .contains(&name[stem.len()..].to_ascii_lowercase())
                {
                    continue;
                }
            }
            children.push(Child {
                name,
                folder: kind.is_dir(),
            });
        }
        // 与 Node 的 readdir 保持一致：Windows 使用文件系统顺序，Unix 按字节排序。
        #[cfg(unix)]
        children.sort_unstable_by(|a, b| a.name.cmp(&b.name));
        Ok(children.into_iter())
    }

    // 每个实例只持有一次扫描的遍历栈。批次间交还线程，由宿主决定是否继续。
    pub fn next_batch(&mut self) -> io::Result<Vec<Entry>> {
        if self.real_root.is_none() {
            let real_root = self.root.canonicalize()?;
            self.stack.push(Directory {
                path: self.root.clone(),
                children: self.children(&self.root)?,
            });
            self.real_root = Some(real_root);
        }
        let mut batch = Vec::with_capacity(BATCH_SIZE);
        while let Some(dir) = self.stack.last_mut() {
            let Some(child) = dir.children.next() else {
                self.stack.pop();
                continue;
            };
            let path = dir.path.join(child.name);
            let depth = (self.stack.len() - 1) as u32;
            let mut metadata = None;
            let lossless = path
                .extension()
                .and_then(|s| s.to_str())
                .is_some_and(|ext| {
                    ext.eq_ignore_ascii_case("wav") || ext.eq_ignore_ascii_case("flac")
                });
            if child.folder || lossless {
                // 枚举和读取可能不在同一批，不能信任先前的文件类型。
                let Ok(real) = path.canonicalize() else {
                    continue;
                };
                if !self
                    .real_root
                    .as_ref()
                    .is_some_and(|root| real.starts_with(root))
                {
                    continue;
                }
                if child.folder {
                    let Ok(children) = self.children(&real) else {
                        continue;
                    };
                    self.stack.push(Directory {
                        path: path.clone(),
                        children,
                    });
                } else {
                    metadata = metadata::read(&real);
                }
            }
            batch.push(Entry {
                path,
                depth,
                folder: child.folder,
                metadata,
            });
            if batch.len() == BATCH_SIZE {
                break;
            }
        }
        Ok(batch)
    }
}
