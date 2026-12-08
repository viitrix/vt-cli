//! Pre-import validation and normalization for dataset archives.
//!
//! The backend importer (`service/base/db_tools.py` / `format_parsers.py`)
//! auto-detects the format of an uploaded archive:
//!
//! - Detection: a `labels/` directory with YOLO `.txt` files plus a
//!   `classes.txt` (two levels above each label file) selects YOLO format 4.
//!   A root-level `manifest.json` is tolerated (it is not COCO/labelme) but is
//!   not part of the conforming layout.
//! - Classification: class-named subdirectories (ImageFolder) select Directory
//!   format 6 — but ONLY when no root-level JSON containing a `"label"` or
//!   `"labels"` key exists. Such a file makes the importer select JSON format 5,
//!   which cannot parse an aggregate manifest and silently imports every image
//!   as unlabeled.
//!
//! This module inspects an exported dataset directory, classifies its kind, and
//! produces a conforming `.zip` archive that the backend parser consumes:
//! detection = `images/` + `labels/*.txt` + `classes.txt`; classification =
//! class-named subdirectories with no misleading root JSON.

use std::collections::BTreeSet;
use std::fs::File;
use std::io::{Read, Seek, Write};
use std::path::{Path, PathBuf};

use zip::write::SimpleFileOptions;
use zip::ZipWriter;

use crate::error::{Result, VtCliError};

/// Image extensions the backend's `get_list_of_files_floders2` accepts.
const IMAGE_EXTS: &[&str] = &[".jpg", ".jpeg", ".png"];

/// Directories that are never class folders (mirrors `_IMAGEFOLDER_SKIP_DIRS`
/// and `get_list_of_files_floders2` exclusions in the backend).
const SKIP_DIRS: &[&str] = &[
    "images",
    "labels",
    "train",
    "test",
    "val",
    "data",
    "Annotations",
    "__MACOSX",
];

/// Backend labeltype codes for `CreateDataset` (short-hand mapping used by the
/// CLI `dataset create` command: 0 -> 1200 detection, 1 -> 1100 classification).
pub const LABELTYPE_DETECTION: i32 = 0;
pub const LABELTYPE_CLASSIFICATION: i32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DatasetKind {
    DetectionYolo,
    Classification,
}

impl DatasetKind {
    /// The CLI `dataset create` short-hand label type for this kind.
    pub fn label_type(self) -> i32 {
        match self {
            DatasetKind::DetectionYolo => LABELTYPE_DETECTION,
            DatasetKind::Classification => LABELTYPE_CLASSIFICATION,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            DatasetKind::DetectionYolo => "detection (YOLO)",
            DatasetKind::Classification => "classification (ImageFolder)",
        }
    }
}

/// Report of a pre-import normalization run.
#[derive(Debug, Clone)]
pub struct NormalizeReport {
    pub kind: DatasetKind,
    pub image_count: usize,
    /// Images that carry a label (detection: box annotations; classification:
    /// membership in a class directory).
    pub labeled_count: usize,
    /// Class names in order of first appearance.
    pub classes: Vec<String>,
    /// Files excluded from the prepared archive (e.g. root `manifest.json`).
    pub removed_files: Vec<String>,
    /// Non-fatal findings surfaced to the user before upload.
    pub warnings: Vec<String>,
}

impl Default for NormalizeReport {
    fn default() -> Self {
        Self {
            kind: DatasetKind::DetectionYolo,
            image_count: 0,
            labeled_count: 0,
            classes: Vec::new(),
            removed_files: Vec::new(),
            warnings: Vec::new(),
        }
    }
}

/// Inspect a directory and decide which dataset kind its layout represents.
///
/// Detection wins when a `labels/` directory contains YOLO `.txt` files
/// (mirrors `_auto_detect_labeltype` priority: `.txt` under `labels/`).
/// Otherwise, two or more top-level image-bearing directories that are not
/// structural skip directories classify as an ImageFolder classification set.
pub fn classify_dir(root: &Path) -> Result<DatasetKind> {
    if !root.is_dir() {
        return Err(VtCliError::Api(format!(
            "precheck source is not a directory: {}",
            root.display()
        )));
    }

    let entries = top_level_entries(root)?;

    // Detection: labels/ containing .txt files (and classes.txt present or a
    // data.yaml) is the backend's YOLO signal.
    let labels_dir = entries
        .iter()
        .find(|p| p.file_name() == Some("labels".as_ref()));
    if let Some(labels_dir) = labels_dir {
        let has_txt = list_files(labels_dir)
            .map(|files| {
                files
                    .iter()
                    .any(|f| f.extension().map(|e| e == "txt").unwrap_or(false))
            })
            .unwrap_or(false);
        let classes_txt = root.join("classes.txt").is_file();
        let data_yaml = root.join("data.yaml").is_file();
        if has_txt && (classes_txt || data_yaml) {
            return Ok(DatasetKind::DetectionYolo);
        }
        if has_txt {
            // labels/ without a class name source still imports as YOLO on the
            // backend (class names default to class_<id>); accept it.
            return Ok(DatasetKind::DetectionYolo);
        }
    }

    // Classification: >= 2 top-level class subdirectories each holding images.
    let class_dirs: Vec<&PathBuf> = entries
        .iter()
        .filter(|p| p.is_dir() && !is_skip_dir(p) && !is_id_dir(p))
        .collect();
    if class_dirs.len() >= 2 {
        let mut image_bearing = 0;
        for dir in &class_dirs {
            let imgs = collect_images(dir)?;
            if !imgs.is_empty() {
                image_bearing += 1;
            }
        }
        if image_bearing >= 2 {
            return Ok(DatasetKind::Classification);
        }
    }

    Err(VtCliError::Api(format!(
        "cannot determine dataset type from {}: expected detection (labels/*.txt + classes.txt) or classification (class-named subdirectories)",
        root.display()
    )))
}

/// Prepare a conforming `.zip` archive at `dst` from the source directory
/// (or already-zipped archive) at `src`, and report what was checked and
/// rewritten.
pub fn normalize_to_zip(src: &Path, dst: &Path) -> Result<NormalizeReport> {
    let kind = classify_dir(src)?;
    let mut report = NormalizeReport {
        kind,
        ..Default::default()
    };

    let file = File::create(dst)?;
    let mut zw = ZipWriter::new(file);
    // Archives are mostly JPEG frames (already compressed); storing them
    // without deflate keeps preparation fast and CPU-cheap at the cost of a
    // few percent of size. Text entries below are small either way.
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);

    match kind {
        DatasetKind::DetectionYolo => normalize_detection(src, &mut zw, &mut report, options)?,
        DatasetKind::Classification => {
            normalize_classification(src, &mut zw, &mut report, options)?
        }
    }

    zw.finish()?;
    Ok(report)
}

fn normalize_detection(
    root: &Path,
    zw: &mut ZipWriter<File>,
    report: &mut NormalizeReport,
    options: SimpleFileOptions,
) -> Result<()> {
    let images_dir = root.join("images");
    if !images_dir.is_dir() {
        return Err(VtCliError::Api(format!(
            "detection dataset missing images/ directory: {}",
            root.display()
        )));
    }
    let labels_dir = root.join("labels");
    if !labels_dir.is_dir() {
        return Err(VtCliError::Api(format!(
            "detection dataset missing labels/ directory: {}",
            root.display()
        )));
    }

    // classes.txt (or data.yaml) must be present for the backend to name
    // classes; copy it verbatim.
    let classes_txt = root.join("classes.txt");
    let classes = if classes_txt.is_file() {
        let content = read_string(&classes_txt)?;
        report.classes = parse_classes(&content);
        zw.start_file("classes.txt", options)?;
        zw.write_all(content.as_bytes())?;
        report.classes.clone()
    } else if root.join("data.yaml").is_file() {
        let content = read_string(&root.join("data.yaml"))?;
        report.classes = parse_yaml_class_names(&content);
        zw.start_file("data.yaml", options)?;
        zw.write_all(content.as_bytes())?;
        report.classes.clone()
    } else {
        return Err(VtCliError::Api(format!(
            "detection dataset missing classes.txt / data.yaml: {}",
            root.display()
        )));
    };

    let images = collect_images(&images_dir)?;
    let labels = list_files(&labels_dir)?;

    for img in &images {
        let rel = img
            .strip_prefix(root)
            .map_err(|_| VtCliError::Api("path error".into()))?;
        zip_copy(zw, options, img, &rel.to_string_lossy())?;
        report.image_count += 1;

        let img_stem = stem(img);
        let label_file = labels_dir.join(format!("{img_stem}.txt"));
        if label_file.is_file() {
            let content = read_string(&label_file)?;
            validate_yolo_label(&content, &classes, report, &label_file);
            if !content.trim().is_empty() {
                report.labeled_count += 1;
            }
            let rel_label = format!("labels/{img_stem}.txt");
            zip_bytes(zw, options, &rel_label, content.as_bytes())?;
        }
        // Background image (no annotations) is legal; the backend imports it
        // as a negative sample.
    }

    // Label files without a matching image cannot be consumed by the backend
    // (it pairs by stem); surface them, and skip copying them into the archive.
    let image_stems: BTreeSet<String> = images.iter().map(|f| stem(f)).collect();
    for label in &labels {
        if label.extension().map(|e| e == "txt").unwrap_or(false)
            && !image_stems.contains(&stem(label))
        {
            report.warnings.push(format!(
                "label file without matching image: {}",
                label.display()
            ));
        }
    }

    // Drop the root manifest.json so the prepared archive contains exactly the
    // conforming layout (labels/ + classes.txt + images/).
    let manifest = root.join("manifest.json");
    if manifest.is_file() {
        report.removed_files.push("manifest.json".to_string());
    }

    Ok(())
}

fn normalize_classification(
    root: &Path,
    zw: &mut ZipWriter<File>,
    report: &mut NormalizeReport,
    options: SimpleFileOptions,
) -> Result<()> {
    let entries = top_level_entries(root)?;
    let mut class_dirs: Vec<PathBuf> = entries
        .into_iter()
        .filter(|p| p.is_dir() && !is_skip_dir(p) && !is_id_dir(p))
        .collect();
    class_dirs.sort();

    if class_dirs.len() < 2 {
        return Err(VtCliError::Api(format!(
            "classification dataset needs at least two class directories: {}",
            root.display()
        )));
    }

    for dir in &class_dirs {
        let images = collect_images(dir)?;
        if images.is_empty() {
            report.warnings.push(format!(
                "class directory contains no images: {}",
                dir.display()
            ));
            continue;
        }
        report.classes.push(
            dir.file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default(),
        );
        for img in &images {
            // Preserve the path relative to the class directory so nested
            // folders survive; the backend labels by top-level dir name.
            let rel = img
                .strip_prefix(dir)
                .map_err(|_| VtCliError::Api("path error".into()))?;
            let entry = format!("{}/{}", class_name(dir), rel.to_string_lossy());
            zip_copy(zw, options, img, &entry)?;
            report.image_count += 1;
            report.labeled_count += 1;
        }
    }

    // The root-level manifest.json is the file that mis-triggers the backend's
    // JSON format 5 detection; it must not ship in the prepared archive.
    let manifest = root.join("manifest.json");
    if manifest.is_file() {
        report.removed_files.push("manifest.json".to_string());
    }

    Ok(())
}

// ======================= helpers =======================

fn top_level_entries(root: &Path) -> Result<Vec<PathBuf>> {
    let mut entries = Vec::new();
    for entry in std::fs::read_dir(root)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        entries.push(entry.path());
    }
    Ok(entries)
}

fn is_skip_dir(p: &Path) -> bool {
    p.file_name()
        .map(|n| SKIP_DIRS.iter().any(|s| n == *s))
        .unwrap_or(false)
}

fn is_id_dir(p: &Path) -> bool {
    p.file_name()
        .map(|n| {
            let n = n.to_string_lossy();
            n.starts_with("d_") || n.starts_with("l_")
        })
        .unwrap_or(false)
}

fn list_files(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_type()?.is_file() {
            files.push(entry.path());
        }
    }
    Ok(files)
}

/// Recursively collect image files under `dir`, sorted for determinism.
fn collect_images(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for entry in std::fs::read_dir(&d)? {
            let entry = entry?;
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path
                .extension()
                .map(|e| {
                    let e = e.to_string_lossy().to_lowercase();
                    IMAGE_EXTS.iter().any(|x| *x == format!(".{e}"))
                })
                .unwrap_or(false)
            {
                out.push(path);
            }
        }
    }
    out.sort();
    Ok(out)
}

fn stem(p: &Path) -> String {
    p.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn class_name(p: &Path) -> String {
    p.file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn read_string(p: &Path) -> Result<String> {
    let mut f = File::open(p)?;
    let mut s = String::new();
    f.read_to_string(&mut s)?;
    Ok(s)
}

fn parse_classes(content: &str) -> Vec<String> {
    let trimmed = content.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    if trimmed.contains(',') {
        trimmed
            .split(',')
            .map(|c| c.trim().to_string())
            .filter(|c| !c.is_empty())
            .collect()
    } else {
        trimmed
            .lines()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty())
            .collect()
    }
}

fn parse_yaml_class_names(content: &str) -> Vec<String> {
    // Minimal: look for a `names:` list or dict. The backend uses PyYAML for
    // the real parse; here we only need class names for validation/reporting.
    let mut names = Vec::new();
    let mut in_names = false;
    for line in content.lines() {
        let line = line.trim();
        if line.starts_with("names:") {
            in_names = true;
            let rest = line.strip_prefix("names:").unwrap_or("").trim();
            if rest.starts_with('[') {
                names = rest
                    .trim_matches(|c| c == '[' || c == ']')
                    .split(',')
                    .map(|c| c.trim().trim_matches('"').trim_matches('\'').to_string())
                    .filter(|c| !c.is_empty())
                    .collect();
                break;
            } else if !rest.is_empty() && !rest.starts_with('#') {
                names.push(rest.to_string());
                break;
            }
            continue;
        }
        if in_names {
            if line.starts_with('-') {
                names.push(
                    line.trim_start_matches('-')
                        .trim()
                        .trim_matches('"')
                        .trim_matches('\'')
                        .to_string(),
                );
            } else if !line.is_empty() && !line.starts_with('#') {
                // dictionary form "0: car" or an unindented key ends the block
                if line.contains(':') {
                    names.push(
                        line.split_once(':')
                            .map(|x| x.1)
                            .unwrap_or("")
                            .trim()
                            .to_string(),
                    );
                } else {
                    break;
                }
            }
        }
    }
    names.retain(|n| !n.is_empty());
    names
}

/// Validate a YOLO label file: each non-empty line is `class_id cx cy w h`
/// with a class id within the classes list and normalized coordinates in
/// [0, 1]. Non-fatal issues become warnings; the file is still shipped so the
/// backend can consume the valid lines (its parser skips malformed ones).
fn validate_yolo_label(
    content: &str,
    classes: &[String],
    report: &mut NormalizeReport,
    label_file: &Path,
) {
    for (idx, raw) in content.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() < 5 {
            report.warnings.push(format!(
                "{}:{}: malformed YOLO line (need 5 fields)",
                label_file.display(),
                idx + 1
            ));
            continue;
        }
        let class_id: i32 = match parts[0].parse() {
            Ok(v) => v,
            Err(_) => {
                report.warnings.push(format!(
                    "{}:{}: class id '{}' is not an integer",
                    label_file.display(),
                    idx + 1,
                    parts[0]
                ));
                continue;
            }
        };
        if class_id < 0 || class_id as usize >= classes.len() {
            report.warnings.push(format!(
                "{}:{}: class id {} out of range (classes: {})",
                label_file.display(),
                idx + 1,
                class_id,
                classes.len()
            ));
            continue;
        }
        for (field, value) in ["cx", "cy", "w", "h"].iter().zip(&parts[1..5]) {
            match value.parse::<f64>() {
                Ok(v) if (0.0..=1.0).contains(&v) => {}
                Ok(_) => report.warnings.push(format!(
                    "{}:{}: {} coordinate {} outside [0,1]",
                    label_file.display(),
                    idx + 1,
                    field,
                    value
                )),
                Err(_) => report.warnings.push(format!(
                    "{}:{}: {} coordinate '{}' is not a number",
                    label_file.display(),
                    idx + 1,
                    field,
                    value
                )),
            }
        }
    }
}

fn zip_bytes<W: Write + Seek>(
    zw: &mut ZipWriter<W>,
    options: SimpleFileOptions,
    name: &str,
    bytes: &[u8],
) -> Result<()> {
    zw.start_file(name, options)?;
    zw.write_all(bytes)?;
    Ok(())
}

fn zip_copy<W: Write + Seek>(
    zw: &mut ZipWriter<W>,
    options: SimpleFileOptions,
    src: &Path,
    name: &str,
) -> Result<()> {
    let mut f = File::open(src)?;
    zw.start_file(name, options)?;
    std::io::copy(&mut f, zw)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 1x1 white JPEG — valid enough that the backend's PIL open/checks pass.
    const TINY_JPEG: &[u8] = &[
        0xff, 0xd8, 0xff, 0xe0, 0x00, 0x10, 0x4a, 0x46, 0x49, 0x46, 0x00, 0x01, 0x01, 0x00, 0x00,
        0x01, 0x00, 0x01, 0x00, 0x00, 0xff, 0xdb, 0x00, 0x43, 0x00, 0x08, 0x06, 0x06, 0x07, 0x06,
        0x05, 0x08, 0x07, 0x07, 0x07, 0x09, 0x09, 0x08, 0x0a, 0x0c, 0x14, 0x0d, 0x0c, 0x0b, 0x0b,
        0x0c, 0x19, 0x12, 0x13, 0x0f, 0x14, 0x1d, 0x1a, 0x1f, 0x1e, 0x1d, 0x1a, 0x1c, 0x1c, 0x20,
        0x24, 0x2e, 0x27, 0x20, 0x22, 0x2c, 0x23, 0x1c, 0x1c, 0x28, 0x37, 0x29, 0x2c, 0x30, 0x31,
        0x34, 0x34, 0x34, 0x1f, 0x27, 0x39, 0x3d, 0x38, 0x32, 0x3c, 0x2e, 0x33, 0x34, 0x32, 0xff,
        0xc0, 0x00, 0x0b, 0x08, 0x00, 0x01, 0x00, 0x01, 0x01, 0x01, 0x11, 0x00, 0xff, 0xc4, 0x00,
        0x1f, 0x00, 0x00, 0x01, 0x05, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b,
        0xff, 0xc4, 0x00, 0xb5, 0x10, 0x00, 0x02, 0x01, 0x03, 0x03, 0x02, 0x04, 0x03, 0x05, 0x05,
        0x04, 0x04, 0x00, 0x00, 0x01, 0x7d, 0x01, 0x02, 0x03, 0x00, 0x04, 0x11, 0x05, 0x12, 0x21,
        0x31, 0x41, 0x06, 0x13, 0x51, 0x61, 0x07, 0x22, 0x71, 0x14, 0x32, 0x81, 0x91, 0xa1, 0x08,
        0x23, 0x42, 0xb1, 0xc1, 0x15, 0x52, 0xd1, 0xf0, 0x24, 0x33, 0x62, 0x72, 0x82, 0x09, 0x0a,
        0x16, 0x17, 0x18, 0x19, 0x1a, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x34, 0x35, 0x36, 0x37,
        0x38, 0x39, 0x3a, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4a, 0x53, 0x54, 0x55, 0x56,
        0x57, 0x58, 0x59, 0x5a, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69, 0x6a, 0x73, 0x74, 0x75,
        0x76, 0x77, 0x78, 0x79, 0x7a, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89, 0x8a, 0x92, 0x93,
        0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9,
        0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba, 0xc2, 0xc3, 0xc4, 0xc5, 0xc6,
        0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4, 0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xe1, 0xe2,
        0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea, 0xf1, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7,
        0xf8, 0xf9, 0xfa, 0xff, 0xc4, 0x00, 0x1f, 0x01, 0x00, 0x03, 0x01, 0x01, 0x01, 0x01, 0x01,
        0x01, 0x01, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x02, 0x03, 0x04, 0x05,
        0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0xff, 0xda, 0x00, 0x0c, 0x03, 0x01, 0x00, 0x02, 0x11,
        0x03, 0x11, 0x00, 0x3f, 0x00, 0xff, 0xd9,
    ];

    fn write_file(path: &Path, bytes: &[u8]) {
        let mut f = File::create(path).unwrap();
        f.write_all(bytes).unwrap();
    }

    fn read_zip_entry(archive: &mut zip::ZipArchive<File>, name: &str) -> String {
        let mut file = archive
            .by_name(name)
            .unwrap_or_else(|e| panic!("missing {name}: {e}"));
        let mut s = String::new();
        file.read_to_string(&mut s).unwrap();
        s
    }

    #[test]
    fn classifies_detection_layout() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        std::fs::create_dir_all(root.join("images")).unwrap();
        std::fs::create_dir_all(root.join("labels")).unwrap();
        write_file(&root.join("classes.txt"), b"car\nperson\n");
        write_file(&root.join("images/img1.jpg"), TINY_JPEG);
        write_file(&root.join("labels/img1.txt"), b"0 0.5 0.5 0.25 0.25\n");
        assert_eq!(classify_dir(root).unwrap(), DatasetKind::DetectionYolo);
    }

    #[test]
    fn classifies_classification_layout() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        std::fs::create_dir_all(root.join("front_open")).unwrap();
        std::fs::create_dir_all(root.join("front_closed")).unwrap();
        write_file(&root.join("front_open/a.jpg"), TINY_JPEG);
        write_file(&root.join("front_closed/b.jpg"), TINY_JPEG);
        write_file(
            &root.join("manifest.json"),
            br#"[{"imgid":"x","image":"a.jpg","label":"front_open"}]"#,
        );
        assert_eq!(classify_dir(root).unwrap(), DatasetKind::Classification);
    }

    #[test]
    fn detection_normalize_preserves_box_and_layout() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let out = root.join("out.zip");
        std::fs::create_dir_all(root.join("images")).unwrap();
        std::fs::create_dir_all(root.join("labels")).unwrap();
        write_file(&root.join("classes.txt"), b"car\nperson\n");
        write_file(&root.join("images/v_1.jpg"), TINY_JPEG);
        write_file(&root.join("images/v_2.jpg"), TINY_JPEG);
        // Labeled sample: normalized -> backend converts to pixel coords.
        write_file(
            &root.join("labels/v_1.txt"),
            b"0 0.5 0.5 0.25 0.25\n1 0.3 0.7 0.1 0.2\n",
        );
        // Background sample: no label file.
        write_file(
            &root.join("manifest.json"),
            br#"[{"imgid":"v_1","image":"v_1.jpg","boxes":["car"]}]"#,
        );

        let report = normalize_to_zip(root, &out).unwrap();
        assert_eq!(report.kind, DatasetKind::DetectionYolo);
        assert_eq!(report.image_count, 2);
        assert_eq!(report.labeled_count, 1);
        assert_eq!(
            report.classes,
            vec!["car".to_string(), "person".to_string()]
        );
        assert!(report.removed_files.contains(&"manifest.json".to_string()));
        assert!(
            report.warnings.is_empty(),
            "unexpected warnings: {:?}",
            report.warnings
        );

        let file = File::open(&out).unwrap();
        let mut archive = zip::ZipArchive::new(file).unwrap();
        let names: Vec<String> = archive.file_names().map(|s| s.to_string()).collect();
        assert!(
            names.contains(&"images/v_1.jpg".to_string()),
            "names: {names:?}"
        );
        assert!(
            names.contains(&"images/v_2.jpg".to_string()),
            "names: {names:?}"
        );
        assert!(
            names.contains(&"labels/v_1.txt".to_string()),
            "names: {names:?}"
        );
        assert!(
            names.contains(&"classes.txt".to_string()),
            "names: {names:?}"
        );
        assert!(
            !names.contains(&"manifest.json".to_string()),
            "names: {names:?}"
        );

        // The label line must survive verbatim: the backend's YOLO parser
        // round-trips it (normalized -> pixel) using the image dimensions.
        let label = read_zip_entry(&mut archive, "labels/v_1.txt");
        assert_eq!(label, "0 0.5 0.5 0.25 0.25\n1 0.3 0.7 0.1 0.2\n");
        let classes = read_zip_entry(&mut archive, "classes.txt");
        assert_eq!(classes, "car\nperson\n");
    }

    #[test]
    fn classification_normalize_drops_manifest() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let out = root.join("out.zip");
        std::fs::create_dir_all(root.join("front_open")).unwrap();
        std::fs::create_dir_all(root.join("front_closed")).unwrap();
        write_file(&root.join("front_open/a.jpg"), TINY_JPEG);
        write_file(&root.join("front_open/b.jpg"), TINY_JPEG);
        write_file(&root.join("front_closed/c.jpg"), TINY_JPEG);
        write_file(
            &root.join("manifest.json"),
            br#"[{"imgid":"a","image":"a.jpg","label":"front_open"}]"#,
        );

        let report = normalize_to_zip(root, &out).unwrap();
        assert_eq!(report.kind, DatasetKind::Classification);
        assert_eq!(report.image_count, 3);
        assert_eq!(report.labeled_count, 3);
        assert_eq!(
            report.classes,
            vec!["front_closed".to_string(), "front_open".to_string()]
        );
        assert_eq!(report.removed_files, vec!["manifest.json".to_string()]);

        let file = File::open(&out).unwrap();
        let mut archive = zip::ZipArchive::new(file).unwrap();
        let names: Vec<String> = archive.file_names().map(|s| s.to_string()).collect();
        assert!(
            names.contains(&"front_open/a.jpg".to_string()),
            "names: {names:?}"
        );
        assert!(
            names.contains(&"front_open/b.jpg".to_string()),
            "names: {names:?}"
        );
        assert!(
            names.contains(&"front_closed/c.jpg".to_string()),
            "names: {names:?}"
        );
        assert!(
            !names.contains(&"manifest.json".to_string()),
            "names: {names:?}"
        );

        // Every sample's label must be recoverable from its class directory.
        for name in ["front_open/a.jpg", "front_open/b.jpg", "front_closed/c.jpg"] {
            let Ok(()) = archive.by_name(name).map(|_| ()) else {
                panic!("sample {name} missing from prepared archive");
            };
        }
    }

    #[test]
    fn label_without_image_is_warned_and_not_shipped() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let out = root.join("out.zip");
        std::fs::create_dir_all(root.join("images")).unwrap();
        std::fs::create_dir_all(root.join("labels")).unwrap();
        write_file(&root.join("classes.txt"), b"car\n");
        write_file(&root.join("images/v_1.jpg"), TINY_JPEG);
        write_file(&root.join("labels/v_1.txt"), b"0 0.5 0.5 0.1 0.1\n");
        write_file(&root.join("labels/orphan.txt"), b"0 0.5 0.5 0.1 0.1\n");

        let report = normalize_to_zip(root, &out).unwrap();
        assert!(report.warnings.iter().any(|w| w.contains("orphan.txt")));

        let file = File::open(&out).unwrap();
        let archive = zip::ZipArchive::new(file).unwrap();
        let names: Vec<String> = archive.file_names().map(|s| s.to_string()).collect();
        assert!(
            !names.contains(&"labels/orphan.txt".to_string()),
            "names: {names:?}"
        );
    }

    #[test]
    fn classify_rejects_unknown_layout() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        std::fs::create_dir_all(root.join("images")).unwrap();
        write_file(&root.join("images/a.jpg"), TINY_JPEG);
        let err = classify_dir(root).unwrap_err();
        assert!(err.to_string().contains("cannot determine dataset type"));
    }
}
