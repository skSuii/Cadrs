//! 内置导出器（DXF / SVG / JSON）与导出器注册表。
//!
//! 本模块只保留 [`Exporter`] trait 的薄封装：
//! - [`DXFExporter`] 转调 [`super::dxf::export`]（ASCII DXF，含 LAYER 表与 BLOCKS 段）；
//! - [`SVGExporter`] 转调 [`super::svg::export`]（按文档包围盒与图层样式的矢量图）；
//! - [`JSONExporter`] 用 `serde_json` 序列化完整 [`Document`]（可原样读回）。
//!
//! 每个格式只有这一套实现，[`ExporterRegistry`] 只是按扩展名分派。

use super::{Exporter, Error};
use crate::data_structure::Document;
use std::path::Path;

/// ASCII DXF 导出器：输出 [`super::dxf::export`] 生成的 DXF 文本（`AC1009` / R12）。
#[derive(Debug, Default, Clone, Copy)]
pub struct DXFExporter;

impl DXFExporter {
    /// 创建 DXF 导出器（无状态，可复用）。
    pub fn new() -> Self {
        Self
    }
}

impl Exporter for DXFExporter {
    fn can_export(&self, extension: &str) -> bool {
        extension.trim_start_matches('.').eq_ignore_ascii_case("dxf")
    }

    fn export_to_file(&self, doc: &Document, filename: &str) -> Result<(), Error> {
        let content = super::dxf::export(doc);
        std::fs::write(filename, content)
            .map_err(|e| Error::ExportError(format!("Failed to write file: {}", e)))
    }

    fn export_to_bytes(&self, doc: &Document) -> Result<Vec<u8>, Error> {
        Ok(super::dxf::export(doc).into_bytes())
    }
}

/// SVG 导出器：输出 [`super::svg::export`] 生成的 SVG 文本。
#[derive(Debug, Default, Clone, Copy)]
pub struct SVGExporter;

impl SVGExporter {
    /// 创建 SVG 导出器（无状态，可复用）。
    pub fn new() -> Self {
        Self
    }
}

impl Exporter for SVGExporter {
    fn can_export(&self, extension: &str) -> bool {
        extension.trim_start_matches('.').eq_ignore_ascii_case("svg")
    }

    fn export_to_file(&self, doc: &Document, filename: &str) -> Result<(), Error> {
        let content = super::svg::export(doc).map_err(Error::ExportError)?;
        std::fs::write(filename, content)
            .map_err(|e| Error::ExportError(format!("Failed to write file: {}", e)))
    }

    fn export_to_bytes(&self, doc: &Document) -> Result<Vec<u8>, Error> {
        super::svg::export(doc)
            .map(String::into_bytes)
            .map_err(Error::ExportError)
    }
}

/// JSON 导出器：把完整 [`Document`] 序列化为可读 JSON（带 2 空格缩进），
/// 可被 `serde_json::from_slice::<Document>` 原样读回。
#[derive(Debug, Default, Clone, Copy)]
pub struct JSONExporter;

impl JSONExporter {
    /// 创建 JSON 导出器（无状态，可复用）。
    pub fn new() -> Self {
        Self
    }

    /// 把文档序列化为格式化 JSON 文本。
    pub fn to_json(&self, doc: &Document) -> Result<String, Error> {
        serde_json::to_string_pretty(doc).map_err(|e| Error::ExportError(e.to_string()))
    }
}

impl Exporter for JSONExporter {
    fn can_export(&self, extension: &str) -> bool {
        extension.trim_start_matches('.').eq_ignore_ascii_case("json")
    }

    fn export_to_file(&self, doc: &Document, filename: &str) -> Result<(), Error> {
        let content = self.to_json(doc)?;
        std::fs::write(filename, content)
            .map_err(|e| Error::ExportError(format!("Failed to write file: {}", e)))
    }

    fn export_to_bytes(&self, doc: &Document) -> Result<Vec<u8>, Error> {
        Ok(self.to_json(doc)?.into_bytes())
    }
}

/// 内置导出器清单，持有按注册顺序排列的导出器实例（DXF、SVG、JSON）。
/// 查找按插入顺序进行，返回第一个声明支持该扩展名的实例。
pub struct ExporterRegistry {
    exporters: Vec<Box<dyn Exporter>>,
}

impl ExporterRegistry {
    /// 创建注册表并一次性登记全部内置导出器（DXF、SVG、JSON）。
    /// 返回可直接使用的实例，无需再手工注册。
    /// # 示例
    /// ```
    /// use cadrs::io::exporter_impl::ExporterRegistry;
    /// let registry = ExporterRegistry::new();
    /// assert!(registry.get_exporter("dxf").is_some());
    /// ```
    pub fn new() -> Self {
        let mut registry = Self {
            exporters: Vec::new(),
        };
        registry.register_all();
        registry
    }

    fn register_all(&mut self) {
        self.exporters.push(Box::new(DXFExporter::new()));
        self.exporters.push(Box::new(SVGExporter::new()));
        self.exporters.push(Box::new(JSONExporter::new()));
    }

    /// 按扩展名查找第一个声明支持该扩展名的导出器。
    /// - `extension`：扩展名，由各导出器的 `can_export` 自行做大小写不敏感判断。
    /// 返回导出器的共享引用；内置清单中不存在的格式（如 `"dwg"`）返回 `None`。
    pub fn get_exporter(&self, extension: &str) -> Option<&dyn Exporter> {
        for exporter in &self.exporters {
            if exporter.can_export(extension) {
                return Some(exporter.as_ref());
            }
        }
        None
    }

    /// 按文件扩展名导出到磁盘，同名文件会被覆盖（有写盘副作用）。
    /// - `doc`：源文档，仅读取，不会被修改。
    /// - `filename`：目标路径，扩展名取最后一个点之后的部分并转为小写。
    /// 成功返回 `()`；无扩展名或格式不被支持时返回中文错误描述，写盘失败则透传导出器的错误文本。
    pub fn export_to_file(&self, doc: &Document, filename: &str) -> Result<(), String> {
        let path = Path::new(filename);
        let extension = path
            .extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| ext.to_lowercase())
            .ok_or("无法获取文件扩展名")?;

        if let Some(exporter) = self.get_exporter(&extension) {
            exporter
                .export_to_file(doc, filename)
                .map_err(|e| e.to_string())
        } else {
            Err(format!("不支持的文件格式: {}", extension))
        }
    }

    /// 把文档导出为内存字节，不产生磁盘副作用。
    /// - `doc`：源文档，仅读取，不会被修改。
    /// - `extension`：目标格式提示，会转为小写后用于选择导出器。
    /// 返回完整的文件内容字节；格式不被支持时返回中文错误描述。
    pub fn export_to_bytes(&self, doc: &Document, extension: &str) -> Result<Vec<u8>, String> {
        let ext = extension.to_lowercase();
        if let Some(exporter) = self.get_exporter(&ext) {
            exporter.export_to_bytes(doc).map_err(|e| e.to_string())
        } else {
            Err(format!("不支持的文件格式: {}", ext))
        }
    }

    /// 列出本注册表实际支持的导出扩展名。
    /// 返回常量列表 `["dxf", "svg", "json"]`，与已登记的导出器集合一致。
    pub fn supported_formats(&self) -> Vec<&'static str> {
        vec!["dxf", "svg", "json"]
    }
}

impl Default for ExporterRegistry {
    fn default() -> Self {
        Self::new()
    }
}

/// 按扩展名直接新建一个导出器实例，无需先构造注册表。
/// - `extension`：扩展名，大小写不敏感。
/// 返回拥有所有权的导出器；`dxf`/`svg`/`json` 之外的扩展名返回 `None`。
/// # 示例
/// ```
/// use cadrs::io::exporter_impl::get_exporter;
/// assert!(get_exporter("dxf").is_some());
/// assert!(get_exporter("dwg").is_none());
/// ```
pub fn get_exporter(extension: &str) -> Option<Box<dyn Exporter>> {
    match extension.trim_start_matches('.').to_lowercase().as_str() {
        "dxf" => Some(Box::new(DXFExporter::new())),
        "svg" => Some(Box::new(SVGExporter::new())),
        "json" => Some(Box::new(JSONExporter::new())),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data_structure::{Entity, EntityGeometry, EntityType};
    use crate::geometry::{Line, Point};

    fn sample_doc() -> Document {
        let mut doc = Document::new("Test".to_string());
        let line = Line::new(Point::new(0.0, 0.0, 0.0), Point::new(100.0, 100.0, 0.0));
        let entity = Entity::new(EntityType::Line, EntityGeometry::Line(line));
        doc.add_entity(entity);
        doc
    }

    #[test]
    fn test_dxf_exporter() {
        let exporter = DXFExporter::new();
        assert!(exporter.can_export("dxf"));
        assert!(!exporter.can_export("dwg"));
    }

    #[test]
    fn test_svg_exporter() {
        let exporter = SVGExporter::new();
        assert!(exporter.can_export("svg"));
        assert!(!exporter.can_export("dxf"));
    }

    #[test]
    fn test_json_exporter() {
        let exporter = JSONExporter::new();
        assert!(exporter.can_export("json"));
        assert!(!exporter.can_export("svg"));
    }

    #[test]
    fn test_exporter_registry() {
        let registry = ExporterRegistry::new();
        assert!(registry.get_exporter("dxf").is_some());
        assert!(registry.get_exporter("svg").is_some());
        assert!(registry.get_exporter("json").is_some());
        assert!(registry.get_exporter("dwg").is_none());
    }

    #[test]
    fn test_document_export() {
        let doc = sample_doc();
        let exporter = DXFExporter::new();
        let bytes = exporter.export_to_bytes(&doc);

        assert!(bytes.is_ok());
        let content = String::from_utf8(bytes.unwrap()).unwrap();
        assert!(content.contains("LINE"));
        assert!(content.contains("SECTION"));
    }

    #[test]
    fn test_json_exporter_roundtrip() {
        let doc = sample_doc();
        let bytes = JSONExporter::new().export_to_bytes(&doc).unwrap();
        let restored: Document = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(restored.entity_count(), 1);
        assert_eq!(restored.name(), "Test");
    }

    #[test]
    fn test_registry_export_matches_module_export() {
        let doc = sample_doc();
        let registry = ExporterRegistry::new();
        let dxf = registry.export_to_bytes(&doc, "dxf").unwrap();
        assert_eq!(String::from_utf8(dxf).unwrap(), crate::io::dxf::export(&doc));
        let svg = registry.export_to_bytes(&doc, "svg").unwrap();
        assert_eq!(
            String::from_utf8(svg).unwrap(),
            crate::io::svg::export(&doc).unwrap()
        );
    }
}