//! 基于 [`GameplayTagContainer`] 的布尔表达式树查询。

use core::fmt;

#[cfg(feature = "reflect")]
use bevy_reflect::Reflect;

use crate::{GameplayTag, GameplayTagContainer};

/// [`GameplayTagQuery::replace_tag_fast`] 或 [`GameplayTagQuery::replace_tags_fast`] 返回的错误。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TagQueryReplaceError {
    /// 查询表达式树中预期的标签槽位数量。
    pub expected: usize,
    /// 实际提供的替换标签数量。
    pub actual: usize,
}

impl fmt::Display for TagQueryReplaceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "GameplayTagQuery tag replacement expected {} tag(s), but received {}.",
            self.expected, self.actual
        )
    }
}

impl std::error::Error for TagQueryReplaceError {}

/// [`GameplayTagQuery`] 布尔表达式树中的节点。
///
/// 使用代数枚举可以在编译期杜绝非法的标签/表达式混合节点以及循环表达式图。
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "reflect", derive(Reflect))]
pub enum GameplayTagQueryExpr {
    /// 容器包含所列标签中的**任意一个**时匹配（层级匹配）。
    AnyTagsMatch(Vec<GameplayTag>),
    /// 容器包含所列标签中的**全部**时匹配（层级匹配）。
    AllTagsMatch(Vec<GameplayTag>),
    /// 容器**不包含**所列标签中的任何一个时匹配（层级匹配）。
    NoTagsMatch(Vec<GameplayTag>),
    /// **任意一个**子表达式匹配时匹配。
    AnyExprMatch(Vec<GameplayTagQueryExpr>),
    /// **全部**子表达式匹配时匹配。
    AllExprMatch(Vec<GameplayTagQueryExpr>),
    /// **没有任何**子表达式匹配时匹配。
    NoExprMatch(Vec<GameplayTagQueryExpr>),
}

impl GameplayTagQueryExpr {
    /// 创建一个 [`Self::AnyTagsMatch`] 叶子表达式。
    pub fn any_tags(tags: impl IntoIterator<Item = GameplayTag>) -> Self {
        Self::AnyTagsMatch(tags.into_iter().collect())
    }

    /// 创建一个 [`Self::AllTagsMatch`] 叶子表达式。
    pub fn all_tags(tags: impl IntoIterator<Item = GameplayTag>) -> Self {
        Self::AllTagsMatch(tags.into_iter().collect())
    }

    /// 创建一个 [`Self::NoTagsMatch`] 叶子表达式。
    pub fn no_tags(tags: impl IntoIterator<Item = GameplayTag>) -> Self {
        Self::NoTagsMatch(tags.into_iter().collect())
    }

    /// 创建一个 [`Self::AnyExprMatch`] 组合表达式。
    pub fn any_expr(exprs: impl IntoIterator<Item = Self>) -> Self {
        Self::AnyExprMatch(exprs.into_iter().collect())
    }

    /// 创建一个 [`Self::AllExprMatch`] 组合表达式。
    pub fn all_expr(exprs: impl IntoIterator<Item = Self>) -> Self {
        Self::AllExprMatch(exprs.into_iter().collect())
    }

    /// 创建一个 [`Self::NoExprMatch`] 组合表达式。
    pub fn no_expr(exprs: impl IntoIterator<Item = Self>) -> Self {
        Self::NoExprMatch(exprs.into_iter().collect())
    }

    /// 若该表达式节点非空，则返回 `true`。
    pub fn is_valid(&self) -> bool {
        match self {
            Self::AnyTagsMatch(tags) | Self::AllTagsMatch(tags) | Self::NoTagsMatch(tags) => {
                !tags.is_empty()
            }
            Self::AnyExprMatch(exprs) | Self::AllExprMatch(exprs) | Self::NoExprMatch(exprs) => {
                !exprs.is_empty()
            }
        }
    }

    /// 若该节点直接求值标签列表，则返回 `true`。
    pub const fn uses_tag_set(&self) -> bool {
        matches!(
            self,
            Self::AnyTagsMatch(_) | Self::AllTagsMatch(_) | Self::NoTagsMatch(_)
        )
    }

    /// 若该节点求值子表达式列表，则返回 `true`。
    pub const fn uses_expr_set(&self) -> bool {
        matches!(
            self,
            Self::AnyExprMatch(_) | Self::AllExprMatch(_) | Self::NoExprMatch(_)
        )
    }

    /// 使用层级标签匹配对 `container` 求值该表达式。
    pub fn matches(&self, container: &GameplayTagContainer) -> bool {
        match self {
            Self::AnyTagsMatch(tags) => tags.iter().any(|&tag| container.has_tag(tag)),
            Self::AllTagsMatch(tags) => tags.iter().all(|&tag| container.has_tag(tag)),
            Self::NoTagsMatch(tags) => !tags.iter().any(|&tag| container.has_tag(tag)),
            Self::AnyExprMatch(exprs) => exprs.iter().any(|expr| expr.matches(container)),
            Self::AllExprMatch(exprs) => exprs.iter().all(|expr| expr.matches(container)),
            Self::NoExprMatch(exprs) => !exprs.iter().any(|expr| expr.matches(container)),
        }
    }

    /// 递归收集该表达式树引用的所有去重标签。
    pub fn collect_tags(&self, out: &mut Vec<GameplayTag>) {
        match self {
            Self::AnyTagsMatch(tags) | Self::AllTagsMatch(tags) | Self::NoTagsMatch(tags) => {
                for &tag in tags {
                    if !out.contains(&tag) {
                        out.push(tag);
                    }
                }
            }
            Self::AnyExprMatch(exprs) | Self::AllExprMatch(exprs) | Self::NoExprMatch(exprs) => {
                for expr in exprs {
                    expr.collect_tags(out);
                }
            }
        }
    }

    /// 统计该表达式树中的叶子标签槽位总数。
    pub fn tag_slot_count(&self) -> usize {
        match self {
            Self::AnyTagsMatch(tags) | Self::AllTagsMatch(tags) | Self::NoTagsMatch(tags) => {
                tags.len()
            }
            Self::AnyExprMatch(exprs) | Self::AllExprMatch(exprs) | Self::NoExprMatch(exprs) => {
                exprs.iter().map(Self::tag_slot_count).sum()
            }
        }
    }

    fn replace_tags_in_place(&mut self, replacements: &[GameplayTag], index: &mut usize) {
        match self {
            Self::AnyTagsMatch(tags) | Self::AllTagsMatch(tags) | Self::NoTagsMatch(tags) => {
                for slot in tags.iter_mut() {
                    *slot = replacements[*index];
                    *index += 1;
                }
            }
            Self::AnyExprMatch(exprs) | Self::AllExprMatch(exprs) | Self::NoExprMatch(exprs) => {
                for expr in exprs.iter_mut() {
                    expr.replace_tags_in_place(replacements, index);
                }
            }
        }
    }
}

/// 针对 [`GameplayTagContainer`] 的可组合布尔查询。
///
/// 空查询（`GameplayTagQuery::default()`）匹配任意容器。
#[derive(Clone, Default, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "reflect", derive(Reflect))]
pub struct GameplayTagQuery {
    expr: Option<GameplayTagQueryExpr>,
    description: String,
}

impl GameplayTagQuery {
    /// 创建一个空查询（匹配任意容器）。
    #[inline]
    pub const fn new() -> Self {
        Self {
            expr: None,
            description: String::new(),
        }
    }

    /// 根据根 [`GameplayTagQueryExpr`] 构建查询。
    pub fn build(expr: GameplayTagQueryExpr) -> Self {
        Self {
            expr: Some(expr),
            description: String::new(),
        }
    }

    /// 为该查询附加可读描述文本。
    pub fn with_description(mut self, description: impl Into<String>) -> Self {
        self.description = description.into();
        self
    }

    /// 返回根表达式（如果存在）。
    #[inline]
    pub fn expr(&self) -> Option<&GameplayTagQueryExpr> {
        self.expr.as_ref()
    }

    /// 返回查询描述。
    #[inline]
    pub fn description(&self) -> &str {
        &self.description
    }

    /// 更新查询描述。
    pub fn set_description(&mut self, description: impl Into<String>) {
        self.description = description.into();
    }

    /// 若查询不包含有效表达式，则返回 `true`。
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.expr.as_ref().is_none_or(|expr| !expr.is_valid())
    }

    /// 对 `container` 求值该查询。空查询恒返回 `true`。
    #[inline]
    pub fn matches(&self, container: &GameplayTagContainer) -> bool {
        match &self.expr {
            Some(expr) if expr.is_valid() => expr.matches(container),
            _ => true,
        }
    }

    /// 将该查询引用的所有去重标签追加到 `out`。
    pub fn collect_tags(&self, out: &mut Vec<GameplayTag>) {
        if let Some(expr) = &self.expr {
            expr.collect_tags(out);
        }
    }

    /// 返回该查询引用的所有去重标签。
    pub fn referenced_tags(&self) -> Vec<GameplayTag> {
        let mut tags = Vec::new();
        self.collect_tags(&mut tags);
        tags
    }

    /// 该查询中的叶子标签槽位总数。
    #[inline]
    pub fn tag_slot_count(&self) -> usize {
        self.expr
            .as_ref()
            .map_or(0, GameplayTagQueryExpr::tag_slot_count)
    }

    /// 无需重建树即可原地替换单槽位查询中的标签。
    pub fn replace_tag_fast(&mut self, tag: GameplayTag) -> Result<(), TagQueryReplaceError> {
        self.replace_tags_fast(&[tag])
    }

    /// 无需重建树即可按前序遍历顺序原地替换所有标签槽位。
    pub fn replace_tags_fast(
        &mut self,
        replacements: &[GameplayTag],
    ) -> Result<(), TagQueryReplaceError> {
        let expected = self.tag_slot_count();
        if replacements.len() != expected {
            return Err(TagQueryReplaceError {
                expected,
                actual: replacements.len(),
            });
        }
        if let Some(expr) = &mut self.expr {
            let mut index = 0;
            expr.replace_tags_in_place(replacements, &mut index);
        }
        Ok(())
    }

    /// 使用 `container` 的显式标签替换所有标签槽位。
    pub fn replace_tags_from_container(
        &mut self,
        container: &GameplayTagContainer,
    ) -> Result<(), TagQueryReplaceError> {
        self.replace_tags_fast(container.explicit_tags())
    }
}
