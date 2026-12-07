//! 数据驱动的标签表定义与 JSON 加载辅助方法。

use core::fmt;
#[cfg(feature = "json")]
use std::path::Path;

#[cfg(feature = "reflect")]
use bevy_reflect::Reflect;

use crate::TagRegisterError;
#[cfg(feature = "json")]
use crate::{GameplayTag, GameplayTagRegistry};

/// GameplayTag 定义表（如 JSON 配置文件）中的单行条目。
///
/// 使用 `serde` 反序列化时，支持 `name`/`desc`、`Name`/`Desc`、`tagName`/`description`
/// 与 `tag_name`/`description` 字段名。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "reflect", derive(Reflect))]
pub struct GameplayTagTableRow {
    /// 点分 GameplayTag 名称（例如 `"Status.Haste"`）。
    #[cfg_attr(
        feature = "serde",
        serde(alias = "Name", alias = "tagName", alias = "tag_name")
    )]
    pub name: String,
    /// 可选的可读描述文本。
    #[cfg_attr(
        feature = "serde",
        serde(default, alias = "Desc", alias = "description")
    )]
    pub desc: String,
}

impl GameplayTagTableRow {
    /// 创建一个新的标签表条目。
    pub fn new(name: impl Into<String>, desc: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            desc: desc.into(),
        }
    }
}

/// 加载 GameplayTag 表时返回的错误。
#[derive(Debug)]
pub enum TagTableLoadError {
    /// 从磁盘读取标签表文件失败。
    Io(std::io::Error),
    /// 解析 JSON 标签表数据失败。
    #[cfg(feature = "json")]
    Json(serde_json::Error),
    /// 表中某个标签条目的名称无效。
    Register(TagRegisterError),
}

impl fmt::Display for TagTableLoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "Failed to read gameplay tag table file: {err}"),
            #[cfg(feature = "json")]
            Self::Json(err) => write!(f, "Failed to parse gameplay tag JSON table: {err}"),
            Self::Register(err) => write!(f, "Failed to register tag from table: {err}"),
        }
    }
}

impl std::error::Error for TagTableLoadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            #[cfg(feature = "json")]
            Self::Json(err) => Some(err),
            Self::Register(err) => Some(err),
        }
    }
}

impl From<std::io::Error> for TagTableLoadError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err)
    }
}

#[cfg(feature = "json")]
impl From<serde_json::Error> for TagTableLoadError {
    fn from(err: serde_json::Error) -> Self {
        Self::Json(err)
    }
}

impl From<TagRegisterError> for TagTableLoadError {
    fn from(err: TagRegisterError) -> Self {
        Self::Register(err)
    }
}

#[cfg(feature = "json")]
impl GameplayTagRegistry {
    /// 解析包含 [`GameplayTagTableRow`] 条目的 JSON 数组并注册所有标签。
    pub fn load_from_json_str(
        &mut self,
        json: &str,
    ) -> Result<Vec<GameplayTag>, TagTableLoadError> {
        let rows: Vec<GameplayTagTableRow> = serde_json::from_str(json)?;
        Ok(self.register_table_rows(rows)?)
    }

    /// 从磁盘读取 JSON 标签表文件并注册所有标签。
    pub fn load_from_json_file(
        &mut self,
        path: impl AsRef<Path>,
    ) -> Result<Vec<GameplayTag>, TagTableLoadError> {
        let text = std::fs::read_to_string(path)?;
        self.load_from_json_str(&text)
    }

    /// 按顺序从磁盘读取多个 JSON 标签表文件并注册所有标签。
    pub fn load_from_json_files<I, P>(
        &mut self,
        paths: I,
    ) -> Result<Vec<GameplayTag>, TagTableLoadError>
    where
        I: IntoIterator<Item = P>,
        P: AsRef<Path>,
    {
        let mut loaded = Vec::new();
        for path in paths {
            loaded.extend(self.load_from_json_file(path)?);
        }
        Ok(loaded)
    }
}
