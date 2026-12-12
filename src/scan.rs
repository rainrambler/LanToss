//! Turn user-selected files and folders into a flat, transfer-ready file list.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

#[derive(Clone, Debug)]
pub struct LocalFile {
    pub path: PathBuf,
    pub name: String,
    pub relative_path: String,
    pub size: u64,
    pub mime: Option<String>,
}

pub fn collect_local_files(inputs: &[PathBuf]) -> Result<Vec<LocalFile>> {
    let mut out = Vec::new();
    for input in inputs {
        let canonical = std::fs::canonicalize(input)
            .with_context(|| format!("路径不存在：{}", input.display()))?;
        let metadata = std::fs::metadata(&canonical)?;
        if metadata.is_file() {
            let base = canonical.parent().unwrap_or(canonical.as_path());
            push_local_file(&mut out, &canonical, base)?;
        } else if metadata.is_dir() {
            let base = canonical
                .parent()
                .unwrap_or(canonical.as_path())
                .to_path_buf();
            for entry in walkdir::WalkDir::new(&canonical)
                .follow_links(false)
                .sort_by_file_name()
            {
                let entry = match entry {
                    Ok(entry) => entry,
                    Err(err) => {
                        tracing::warn!("跳过无法读取的路径: {err}");
                        continue;
                    }
                };
                if entry.file_type().is_symlink() || !entry.file_type().is_file() {
                    continue;
                }
                push_local_file(&mut out, entry.path(), &base)?;
                if out.len() > crate::model::MAX_FILES {
                    bail!("文件数量超过上限（{}）", crate::model::MAX_FILES);
                }
            }
        } else {
            bail!("不支持的路径类型：{}", input.display());
        }
    }
    out.sort_by(|a, b| a.relative_path.cmp(&b.relative_path));
    Ok(out)
}

fn push_local_file(out: &mut Vec<LocalFile>, path: &Path, base: &Path) -> Result<()> {
    let metadata = std::fs::metadata(path)?;
    if !metadata.is_file() {
        return Ok(());
    }
    let relative = path
        .strip_prefix(base)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/");
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| relative.clone());
    let relative = if relative.is_empty() {
        name.clone()
    } else {
        relative
    };
    out.push(LocalFile {
        path: path.to_path_buf(),
        name,
        relative_path: relative,
        size: metadata.len(),
        mime: mime_guess::from_path(path).first().map(|m| m.to_string()),
    });
    Ok(())
}
