//! 标准化的 require / ignore / query 标签条件校验。

#[cfg(feature = "reflect")]
use bevy_reflect::Reflect;

use crate::{GameplayTagContainer, GameplayTagQuery, GameplayTagQueryExpr};

/// 供 GameplayEffects、GameplayAbilities 与玩法规则使用的组合标签条件。
///
/// 当目标容器同时满足以下条件时，即视为满足要求：
/// 1. 拥有 `require_tags` 中的**全部**标签；且
/// 2. **不包含** `ignore_tags` 中的任何标签；且
/// 3. `tag_query` 为空，或与容器匹配。
#[derive(Clone, Default, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "reflect", derive(Reflect))]
pub struct GameplayTagRequirements {
    /// 必须全部存在的标签（层级匹配）。
    pub require_tags: GameplayTagContainer,
    /// 均不得存在的标签（层级匹配）。
    pub ignore_tags: GameplayTagContainer,
    /// 可选的附加布尔查询，非空时必须匹配。
    pub tag_query: GameplayTagQuery,
}

impl GameplayTagRequirements {
    /// 创建一个空的条件结构（任意容器均满足）。
    #[inline]
    pub const fn new() -> Self {
        Self {
            require_tags: GameplayTagContainer::new(),
            ignore_tags: GameplayTagContainer::new(),
            tag_query: GameplayTagQuery::new(),
        }
    }

    /// 当 `require_tags`、`ignore_tags` 和 `tag_query` 均为空时返回 `true`。
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.require_tags.is_empty() && self.ignore_tags.is_empty() && self.tag_query.is_empty()
    }

    /// 判断 `container` 是否满足所有标签条件。
    #[inline]
    pub fn requirements_met(&self, container: &GameplayTagContainer) -> bool {
        container.has_all(&self.require_tags)
            && !container.has_any(&self.ignore_tags)
            && self.tag_query.matches(container)
    }

    /// 将 `require_tags` 与 `ignore_tags` 转换为等价的 [`GameplayTagQuery`]。
    ///
    /// 对应 UE 中的 `ConvertTagFieldsToTagQuery()`。
    pub fn to_tag_query(&self) -> GameplayTagQuery {
        let has_require = !self.require_tags.is_empty();
        let has_ignore = !self.ignore_tags.is_empty();

        match (has_require, has_ignore) {
            (false, false) => GameplayTagQuery::new(),
            (true, true) => {
                let req = GameplayTagQueryExpr::all_tags(self.require_tags.iter().copied());
                let ign = GameplayTagQueryExpr::no_tags(self.ignore_tags.iter().copied());
                GameplayTagQuery::build(GameplayTagQueryExpr::all_expr([req, ign]))
            }
            (true, false) => {
                let req = GameplayTagQueryExpr::all_tags(self.require_tags.iter().copied());
                GameplayTagQuery::build(GameplayTagQueryExpr::all_expr([req]))
            }
            (false, true) => {
                let ign = GameplayTagQueryExpr::no_tags(self.ignore_tags.iter().copied());
                GameplayTagQuery::build(GameplayTagQueryExpr::all_expr([ign]))
            }
        }
    }
}
