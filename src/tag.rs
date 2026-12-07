//! 核心 GameplayTag 句柄、校验后的标签名称及错误类型。

use core::{
    cmp::Ordering,
    fmt,
    hash::{Hash, Hasher},
    num::NonZeroU32,
    str::FromStr,
};

#[cfg(feature = "reflect")]
use bevy_reflect::Reflect;

/// 已注册 GameplayTag 的紧凑运行时句柄。
///
/// 由 [`crate::GameplayTagRegistry`] 创建的 `GameplayTag` 始终有效。
/// 缺失或未注册的标签请使用 `Option<GameplayTag>` 表示，受益于 `NonZeroU32` 的空位优化，
/// 它同样仅占 4 字节。
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
#[cfg_attr(feature = "reflect", derive(Reflect))]
pub struct GameplayTag(NonZeroU32);

impl GameplayTag {
    #[inline]
    pub(crate) fn from_index(index: usize) -> Result<Self, TagRegisterError> {
        let raw = u32::try_from(index)
            .ok()
            .and_then(|v| v.checked_add(1))
            .and_then(NonZeroU32::new)
            .ok_or(TagRegisterError::CapacityExceeded)?;
        Ok(Self(raw))
    }

    #[inline]
    pub(crate) const fn index(self) -> usize {
        (self.0.get() - 1) as usize
    }

    /// 返回底层的非零数字标识符。
    #[inline]
    pub const fn raw(self) -> u32 {
        self.0.get()
    }
}

impl fmt::Display for GameplayTag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "GameplayTag(#{})", self.0)
    }
}

/// 校验或注册 GameplayTag 名称时返回的错误。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TagRegisterError {
    /// 提供的标签名称为空或仅包含空白字符。
    EmptyName,
    /// 以 `.` 分隔的某一段为空（例如 `".A"`、`"A."`、`"A..B"`）。
    EmptySegment {
        /// 原始输入字符串。
        raw: String,
    },
    /// 注册表中的不同标签数量超过了 `u32::MAX`。
    CapacityExceeded,
}

impl fmt::Display for TagRegisterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyName => write!(f, "GameplayTag name cannot be empty."),
            Self::EmptySegment { raw } => {
                write!(f, "GameplayTag name contains an empty segment: '{raw}'.")
            }
            Self::CapacityExceeded => write!(f, "GameplayTagRegistry capacity exceeded."),
        }
    }
}

impl std::error::Error for TagRegisterError {}

/// 在 [`crate::GameplayTagRegistry`] 中解析标签名称时返回的错误。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TagResolveError {
    /// 标签名称尚未在注册表中注册。
    Unregistered {
        /// 请求的标签名称。
        name: String,
    },
}

impl fmt::Display for TagResolveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unregistered { name } => {
                write!(f, "GameplayTag '{name}' is not registered.")
            }
        }
    }
}

impl std::error::Error for TagResolveError {}

/// 将原始的点分标签名称拆分并校验为去除空白的非空段列表。
pub(crate) fn parse_tag_segments(raw: &str) -> Result<Vec<&str>, TagRegisterError> {
    if raw.trim().is_empty() {
        return Err(TagRegisterError::EmptyName);
    }

    let mut segments = Vec::new();
    for segment in raw.split('.') {
        let trimmed = segment.trim();
        if trimmed.is_empty() {
            return Err(TagRegisterError::EmptySegment {
                raw: raw.to_owned(),
            });
        }
        segments.push(trimmed);
    }

    Ok(segments)
}

/// 规范化标签名称以进行大小写不敏感查找（`OrdinalIgnoreCase` 语义）。
#[inline]
pub(crate) fn normalize_tag_key(name: &str) -> String {
    name.to_lowercase()
}

/// 经过校验的 GameplayTag 名称，用于配置编辑与序列化。
///
/// 相等比较、哈希与排序均不区分大小写，同时保留解析时提供的规范拼写。
#[derive(Clone, Debug)]
#[cfg_attr(feature = "reflect", derive(Reflect))]
pub struct GameplayTagName(String);

impl GameplayTagName {
    /// 解析并校验点分标签名称，同时去除每段前后的空白字符。
    pub fn parse(raw: &str) -> Result<Self, TagRegisterError> {
        let segments = parse_tag_segments(raw)?;
        Ok(Self(segments.join(".")))
    }

    /// 返回规范的点分标签名称字符串。
    #[inline]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl AsRef<str> for GameplayTagName {
    #[inline]
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl fmt::Display for GameplayTagName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for GameplayTagName {
    type Err = TagRegisterError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

impl TryFrom<&str> for GameplayTagName {
    type Error = TagRegisterError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        Self::parse(value)
    }
}

impl TryFrom<String> for GameplayTagName {
    type Error = TagRegisterError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl PartialEq for GameplayTagName {
    fn eq(&self, other: &Self) -> bool {
        if self.0.is_ascii() && other.0.is_ascii() {
            self.0.eq_ignore_ascii_case(&other.0)
        } else {
            normalize_tag_key(&self.0) == normalize_tag_key(&other.0)
        }
    }
}

impl Eq for GameplayTagName {}

impl Hash for GameplayTagName {
    fn hash<H: Hasher>(&self, state: &mut H) {
        if self.0.is_ascii() {
            for b in self.0.bytes() {
                b.to_ascii_lowercase().hash(state);
            }
        } else {
            normalize_tag_key(&self.0).hash(state);
        }
    }
}

impl PartialOrd for GameplayTagName {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for GameplayTagName {
    fn cmp(&self, other: &Self) -> Ordering {
        if self.0.is_ascii() && other.0.is_ascii() {
            self.0
                .bytes()
                .map(|b| b.to_ascii_lowercase())
                .cmp(other.0.bytes().map(|b| b.to_ascii_lowercase()))
        } else {
            normalize_tag_key(&self.0).cmp(&normalize_tag_key(&other.0))
        }
    }
}

#[cfg(feature = "serde")]
impl serde::Serialize for GameplayTagName {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(&self.0)
    }
}

#[cfg(feature = "serde")]
impl<'de> serde::Deserialize<'de> for GameplayTagName {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let raw = String::deserialize(deserializer)?;
        Self::parse(&raw).map_err(serde::de::Error::custom)
    }
}
