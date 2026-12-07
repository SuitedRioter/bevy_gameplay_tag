use bevy_app::{App, Update};
use bevy_ecs::prelude::*;
use bevy_gameplay_tag::{
    GameplayTagTableRow, TagQueryReplaceError, TagRegisterError, TagResolveError,
    apply_entity_tag_changes, clear_entity_gameplay_tags, notify_entity_tag_stack_change,
    prelude::*, set_entity_tag_count, update_entity_tag_count, update_entity_tag_counts,
};

define_gameplay_tags! {
    /// 通过宏声明的示例战斗标签。
    pub struct CombatTags {
        pub status: "Status",
        pub status_burn: "Status.Debuff.Burn" => "Periodic fire damage",
        pub status_freeze: "Status.Debuff.Freeze" => "Unable to act",
        pub status_haste: "Status.Buff.Haste",
        pub status_stealth: "Status.Buff.Stealth",
        pub status_exposed: "Status.Debuff.Exposed",
        pub ability_fireball: "Ability.Skill.Fireball",
        pub cue_hit_fire: "GameplayCue.Hit.Fire",
    }
}

#[test]
fn registry_validation_hierarchy_and_case_insensitivity() {
    let mut reg = GameplayTagRegistry::new();

    assert_eq!(reg.register(""), Err(TagRegisterError::EmptyName));
    assert_eq!(reg.register("   "), Err(TagRegisterError::EmptyName));
    assert!(matches!(
        reg.register(".Status"),
        Err(TagRegisterError::EmptySegment { .. })
    ));
    assert!(matches!(
        reg.register("Status."),
        Err(TagRegisterError::EmptySegment { .. })
    ));
    assert!(matches!(
        reg.register("Status..Burn"),
        Err(TagRegisterError::EmptySegment { .. })
    ));
    assert!(matches!(
        reg.register("Status. .Burn"),
        Err(TagRegisterError::EmptySegment { .. })
    ));

    let v0 = reg.registration_version();
    let burn = reg
        .register_with_desc(" Status . Debuff . Burn ", "Burns over time")
        .unwrap();
    let v1 = reg.registration_version();
    assert!(v1 > v0);

    // 自动创建隐式父节点。
    let status = reg.request("status").unwrap();
    let debuff = reg.request("STATUS.DEBUFF").unwrap();
    assert_eq!(reg.name(status), Some("Status"));
    assert_eq!(reg.name(debuff), Some("Status.Debuff"));
    assert_eq!(reg.name(burn), Some("Status.Debuff.Burn"));
    assert_eq!(reg.short_name(burn), Some("Burn"));
    assert_eq!(reg.description(burn), Some("Burns over time"));
    assert!(!reg.node(status).unwrap().is_explicit());
    assert!(!reg.node(debuff).unwrap().is_explicit());
    assert!(reg.node(burn).unwrap().is_explicit());

    // 将隐式父节点提升为显式节点会递增版本号并更新描述。
    let debuff_promoted = reg
        .register_with_desc("status.debuff", "Negative status effects")
        .unwrap();
    assert_eq!(debuff_promoted, debuff);
    assert!(reg.node(debuff).unwrap().is_explicit());
    assert_eq!(reg.description(debuff), Some("Negative status effects"));
    assert_eq!(reg.name(debuff), Some("Status.Debuff")); // 保留规范拼写。
    assert!(reg.registration_version() > v1);

    // 直接父链顺序严格为 子 -> 父 -> 根（而非字典序）。
    let z_a_m = reg.register("Z.A.M").unwrap();
    let z_a = reg.request("Z.A").unwrap();
    let z = reg.request("Z").unwrap();
    assert_eq!(reg.direct_parent_chain(z_a_m), &[z_a_m, z_a, z]);

    // 非对称层级匹配。
    assert!(reg.matches_tag(burn, burn));
    assert!(reg.matches_tag(burn, debuff));
    assert!(reg.matches_tag(burn, status));
    assert!(!reg.matches_tag(status, burn));
    assert!(!reg.matches_tag(debuff, burn));

    assert!(reg.matches_tag_exact(burn, burn));
    assert!(!reg.matches_tag_exact(burn, status));

    // 请求缺失或空白标签返回 None。
    assert_eq!(reg.request(""), None);
    assert_eq!(reg.request("   "), None);
    assert_eq!(reg.request("Status.Missing"), None);
    assert_eq!(reg.request_or_warn("Status.Missing"), None);

    // 按名称排序（不区分大小写的字典序）。
    let sorted_names: Vec<&str> = reg
        .registered_tags_sorted_by_name()
        .into_iter()
        .map(|t| reg.name(t).unwrap())
        .collect();
    assert_eq!(
        sorted_names,
        vec![
            "Status",
            "Status.Debuff",
            "Status.Debuff.Burn",
            "Z",
            "Z.A",
            "Z.A.M",
        ]
    );
}

#[test]
fn tag_name_parsing_equality_and_json_loader() {
    let a = GameplayTagName::parse(" Status . Haste ").unwrap();
    let b = GameplayTagName::parse("status.haste").unwrap();
    assert_eq!(a.as_str(), "Status.Haste");
    assert_eq!(a, b);

    #[cfg(feature = "json")]
    {
        let serialized = serde_json::to_string(&a).unwrap();
        assert_eq!(serialized, "\"Status.Haste\"");
        let deserialized: GameplayTagName = serde_json::from_str(&serialized).unwrap();
        assert_eq!(deserialized, a);

        let bad: Result<GameplayTagName, _> = serde_json::from_str("\"A..B\"");
        assert!(bad.is_err());

        // 支持 Name/Desc、tagName/description、tag_name/description 与 name/desc 别名。
        let json = r#"[
            { "Name": "Status.Haste", "Desc": "Speed up" },
            { "tagName": "Status.Freeze", "description": "Frozen solid" },
            { "tag_name": "Status.Damaged", "description": "Recently hit", "path": "" },
            { "name": "Ability.Skill.Fire" }
        ]"#;
        let mut reg = GameplayTagRegistry::new();
        let tags = reg.load_from_json_str(json).unwrap();
        assert_eq!(tags.len(), 4);
        assert_eq!(reg.description(tags[0]), Some("Speed up"));
        assert_eq!(reg.description(tags[1]), Some("Frozen solid"));
        assert_eq!(reg.description(tags[2]), Some("Recently hit"));
        assert_eq!(reg.description(tags[3]), Some(""));
        assert!(reg.request("Status").is_some());
        assert!(reg.request("Ability.Skill").is_some());

        // 从文件加载。
        let temp_path = std::env::temp_dir().join("bevy_gameplay_tag_test_table.json");
        std::fs::write(&temp_path, json).unwrap();
        let mut reg2 = GameplayTagRegistry::new();
        let loaded = reg2.load_from_json_file(&temp_path).unwrap();
        let _ = std::fs::remove_file(&temp_path);
        assert_eq!(loaded.len(), 4);
        assert_eq!(reg2.len(), reg.len());

        // 加载项目内置示例 JSON 文件。
        let mut app = App::new();
        app.add_plugins(GameplayTagPlugin)
            .register_gameplay_tags_from_json_file("examples/tag_data.json");
        let example_reg = app.world().resource::<GameplayTagRegistry>();
        assert!(example_reg.request("Status.Damaged").is_some());
        assert!(example_reg.request("Buff.Strength").is_some());
        assert!(example_reg.request("Item.Type.Equipment.Weapon").is_some());
    }

    // 不依赖 JSON 的表行注册。
    let mut reg3 = GameplayTagRegistry::new();
    let rows = vec![GameplayTagTableRow::new("State.Alive", "Entity is alive")];
    let registered = reg3.register_table_rows(rows).unwrap();
    assert_eq!(registered.len(), 1);
    assert_eq!(reg3.description(registered[0]), Some("Entity is alive"));

    let resolved = reg3.resolve_container(["State.Alive"]).unwrap();
    assert!(resolved.has_tag(reg3.request("State").unwrap()));
    assert_eq!(
        reg3.resolve_container(["State.Unknown"]),
        Err(TagResolveError::Unregistered {
            name: "State.Unknown".to_owned()
        })
    );
}

#[test]
fn container_operations_and_invariants() {
    let mut reg = GameplayTagRegistry::new();
    let tags = CombatTags::register(&mut reg);
    let debuff = reg.request("Status.Debuff").unwrap();

    let mut c = GameplayTagContainer::new();
    assert!(c.is_empty());
    assert_eq!(c.mutation_version(), 0);

    assert!(c.add_tag(tags.status_burn, &reg));
    assert!(!c.add_tag(tags.status_burn, &reg)); // 重复添加为空操作。
    assert_eq!(c.len(), 1);
    assert_eq!(c.mutation_version(), 1);

    assert!(c.has_tag(tags.status_burn));
    assert!(c.has_tag(debuff));
    assert!(c.has_tag(tags.status));
    assert!(c.has_tag_exact(tags.status_burn));
    assert!(!c.has_tag_exact(debuff));
    assert!(!c.has_tag_exact(tags.status));

    // 空容器语义：has_all(empty) == true，has_any(empty) == false。
    let empty = GameplayTagContainer::new();
    assert!(c.has_all(&empty));
    assert!(c.has_all_exact(&empty));
    assert!(!c.has_any(&empty));
    assert!(!c.has_any_exact(&empty));

    // 添加共享 Status.Debuff 的同级标签。
    c.add_tag(tags.status_freeze, &reg);
    assert_eq!(c.len(), 2);

    // 移除其中一个同级标签时保留共享的隐式父标签。
    assert!(c.remove_tag(tags.status_burn, &reg));
    assert!(!c.has_tag(tags.status_burn));
    assert!(c.has_tag(debuff));
    assert!(c.has_tag(tags.status));

    // 移除最后一个同级标签时清除隐式父标签。
    assert!(c.remove_tag(tags.status_freeze, &reg));
    assert!(c.is_empty());
    assert!(!c.has_tag(debuff));
    assert!(!c.has_tag(tags.status));
    assert!(c.parent_tags().is_empty());

    // PartialEq 忽略 mutation_version。
    assert_eq!(c, empty);

    // filter 与 filter_exact 对比。
    let mut source = GameplayTagContainer::from_tags(
        [tags.status_burn, tags.status_haste, tags.ability_fireball],
        &reg,
    );
    let status_only = GameplayTagContainer::from_tag(tags.status, &reg);

    let filtered = source.filter(&status_only, &reg);
    assert!(filtered.has_tag_exact(tags.status_burn));
    assert!(filtered.has_tag_exact(tags.status_haste));
    assert!(!filtered.has_tag_exact(tags.ability_fireball));
    assert!(filtered.has_tag(debuff)); // 结果保持 parent_tags 不变量！

    let filtered_exact = source.filter_exact(&status_only, &reg);
    assert!(filtered_exact.is_empty());

    // with_parents 将显式标签与父标签展平至 explicit_tags。
    let flat = GameplayTagContainer::from_tag(tags.status_burn, &reg).with_parents();
    assert!(flat.has_tag_exact(tags.status_burn));
    assert!(flat.has_tag_exact(debuff));
    assert!(flat.has_tag_exact(tags.status));
    assert!(flat.parent_tags().is_empty());

    // remove_tags 批量移除。
    let to_remove = GameplayTagContainer::from_tags([tags.status_burn, tags.status_haste], &reg);
    assert_eq!(source.remove_tags(&to_remove, &reg), 2);
    assert_eq!(source.explicit_tags(), &[tags.ability_fireball]);
    assert!(!source.has_tag(tags.status));
}

#[test]
fn query_and_requirements_evaluation() {
    let mut reg = GameplayTagRegistry::new();
    let tags = CombatTags::register(&mut reg);

    // 空查询匹配任意容器。
    let empty_query = GameplayTagQuery::new();
    assert!(empty_query.is_empty());
    assert!(empty_query.matches(&GameplayTagContainer::new()));

    // (Status.Buff.Haste 且 Status) 且 非 Status.Debuff.Freeze
    let query = GameplayTagQuery::build(GameplayTagQueryExpr::all_expr([
        GameplayTagQueryExpr::all_tags([tags.status_haste, tags.status]),
        GameplayTagQueryExpr::no_tags([tags.status_freeze]),
    ]))
    .with_description("Hasted and not frozen");

    assert!(!query.is_empty());
    assert_eq!(query.description(), "Hasted and not frozen");
    assert_eq!(query.tag_slot_count(), 3);
    assert_eq!(
        query.referenced_tags(),
        vec![tags.status_haste, tags.status, tags.status_freeze]
    );

    let hasted = GameplayTagContainer::from_tag(tags.status_haste, &reg);
    assert!(query.matches(&hasted));

    let hasted_and_frozen =
        GameplayTagContainer::from_tags([tags.status_haste, tags.status_freeze], &reg);
    assert!(!query.matches(&hasted_and_frozen));

    // AnyExprMatch 与 NoExprMatch。
    let or_not_query = GameplayTagQuery::build(GameplayTagQueryExpr::no_expr([
        GameplayTagQueryExpr::any_tags([tags.status_freeze, tags.status_burn]),
    ]));
    assert!(or_not_query.matches(&hasted));
    assert!(!or_not_query.matches(&hasted_and_frozen));

    // 快速替换标签槽位。
    let mut single_slot =
        GameplayTagQuery::build(GameplayTagQueryExpr::any_tags([tags.status_burn]));
    assert!(single_slot.matches(&GameplayTagContainer::from_tag(tags.status_burn, &reg)));
    single_slot.replace_tag_fast(tags.status_freeze).unwrap();
    assert!(!single_slot.matches(&GameplayTagContainer::from_tag(tags.status_burn, &reg)));
    assert!(single_slot.matches(&GameplayTagContainer::from_tag(tags.status_freeze, &reg)));

    assert_eq!(
        single_slot.replace_tags_fast(&[tags.status_burn, tags.status_freeze]),
        Err(TagQueryReplaceError {
            expected: 1,
            actual: 2
        })
    );

    // GameplayTagRequirements 与 to_tag_query 的等价性。
    let mut req = GameplayTagRequirements::new();
    assert!(req.is_empty());
    req.require_tags.add_tag(tags.status_haste, &reg);
    req.ignore_tags.add_tag(tags.status_freeze, &reg);
    assert!(!req.is_empty());

    assert!(req.requirements_met(&hasted));
    assert!(!req.requirements_met(&hasted_and_frozen));

    let converted = req.to_tag_query();
    assert!(converted.matches(&hasted));
    assert!(!converted.matches(&hasted_and_frozen));

    // 附加 tag_query 与 require/ignore 联合生效。
    req.tag_query = GameplayTagQuery::build(GameplayTagQueryExpr::any_tags([tags.status_stealth]));
    assert!(!req.requirements_met(&hasted));
    let hasted_stealth =
        GameplayTagContainer::from_tags([tags.status_haste, tags.status_stealth], &reg);
    assert!(req.requirements_met(&hasted_stealth));
}

#[test]
fn count_container_stacking_effective_delta_and_batch_semantics() {
    let mut reg = GameplayTagRegistry::new();
    let tags = CombatTags::register(&mut reg);
    let debuff = reg.request("Status.Debuff").unwrap();

    let mut counts = GameplayTagCountContainer::new();
    let mut changes = Vec::new();

    // 连续两次添加 Status.Debuff.Burn。
    assert!(counts.update_tag_count(tags.status_burn, 1, &reg, &mut changes));
    assert_eq!(
        changes,
        vec![
            TagCountChange {
                tag: tags.status_burn,
                old_count: 0,
                new_count: 1
            },
            TagCountChange {
                tag: debuff,
                old_count: 0,
                new_count: 1
            },
            TagCountChange {
                tag: tags.status,
                old_count: 0,
                new_count: 1
            },
        ]
    );
    changes.clear();

    // 第二层叠加不会跨越 0 <-> >0 边界。
    assert!(!counts.update_tag_count(tags.status_burn, 1, &reg, &mut changes));
    assert_eq!(counts.explicit_count(tags.status_burn), 2);
    assert_eq!(counts.count(tags.status_burn), 2);
    assert_eq!(counts.count(debuff), 2);
    assert_eq!(counts.count(tags.status), 2);
    assert!(changes.iter().all(|c| !c.is_significant()));
    changes.clear();

    // 移除未显式存在的隐式父标签必须是空操作。
    assert!(!counts.update_tag_count(debuff, -1, &reg, &mut changes));
    assert!(changes.is_empty());
    assert_eq!(counts.count(debuff), 2);

    // 添加同级标签 Status.Debuff.Freeze（1 层）。
    assert!(counts.update_tag_count(tags.status_freeze, 1, &reg, &mut changes));
    assert_eq!(counts.count(debuff), 3);
    assert_eq!(counts.count(tags.status), 3);
    changes.clear();

    // 对 Burn 过度扣减 -10 必须将有效增量钳制为 -2（不可破坏 Freeze 的计数！）。
    assert!(counts.update_tag_count(tags.status_burn, -10, &reg, &mut changes));
    assert_eq!(counts.explicit_count(tags.status_burn), 0);
    assert_eq!(counts.count(tags.status_burn), 0);
    assert_eq!(counts.count(debuff), 1); // Freeze 仍然贡献 1 层！
    assert_eq!(counts.count(tags.status), 1);
    assert!(!counts.has_tag(tags.status_burn));
    assert!(counts.has_tag(debuff));
    assert!(counts.has_tag(tags.status_freeze));
    changes.clear();

    // 层数通知沿直接父链发出 old == new 的记录。
    counts.notify_stack_count_change(tags.status_freeze, &reg, &mut changes);
    assert_eq!(
        changes,
        vec![
            TagCountChange {
                tag: tags.status_freeze,
                old_count: 1,
                new_count: 1
            },
            TagCountChange {
                tag: debuff,
                old_count: 1,
                new_count: 1
            },
            TagCountChange {
                tag: tags.status,
                old_count: 1,
                new_count: 1
            },
        ]
    );
    assert!(
        changes
            .iter()
            .all(|c| c.is_stack_notification() && !c.is_significant())
    );
    changes.clear();

    // set_tag_count 直接设置显式计数。
    assert!(!counts.set_tag_count(tags.status_freeze, 3, &reg, &mut changes));
    assert_eq!(counts.explicit_count(tags.status_freeze), 3);
    assert_eq!(counts.count(tags.status), 3);
    changes.clear();

    // 即使未调用 finish()，RAII TagCountBatch 在析构时也会重建父标签。
    {
        let mut batch = counts.batch(&reg, &mut changes);
        batch.set_tag_count(tags.status_freeze, 0);
        batch.update_tag_count(tags.status_haste, 1);
    }
    assert!(!counts.has_tag(tags.status_freeze));
    assert!(!counts.has_tag(debuff));
    assert!(counts.has_tag(tags.status_haste));
    assert!(counts.has_tag(tags.status));
    assert_eq!(counts.count(tags.status), 1);
}

#[derive(Resource, Default)]
struct RecordedEvents {
    added: Vec<(Entity, GameplayTag)>,
    removed: Vec<(Entity, GameplayTag)>,
    count_changed: Vec<(Entity, GameplayTag, u32, u32)>,
    messages: Vec<(Entity, TagCountChange)>,
    saw_both_tags_in_first_observer: bool,
}

#[test]
fn ecs_commands_observers_messages_and_batch_visibility() {
    let mut app = App::new();
    app.add_plugins(GameplayTagPlugin)
        .init_resource::<CombatTags>()
        .init_resource::<RecordedEvents>();

    let tags = *app.world().resource::<CombatTags>();
    let actor = app.world_mut().spawn(GameplayTags::new()).id();

    // 全局观察者在批次分发期间检查已提交的状态。
    app.add_observer(
        move |on: On<GameplayTagAdded>,
              mut log: ResMut<RecordedEvents>,
              query: Query<&GameplayTags>| {
            log.added.push((on.entity, on.tag));
            if on.tag == tags.status_burn {
                let owned = query.get(on.entity).unwrap();
                // 在首个观察者执行前，Burn 与 Freeze 必须均已提交！
                if owned.has_tag(tags.status_burn)
                    && owned.has_tag(tags.status_freeze)
                    && owned.count(tags.status) == 2
                {
                    log.saw_both_tags_in_first_observer = true;
                }
            }
        },
    );

    app.add_observer(
        |on: On<GameplayTagRemoved>, mut log: ResMut<RecordedEvents>| {
            log.removed.push((on.entity, on.tag));
        },
    );

    app.add_observer(
        |on: On<GameplayTagCountChanged>, mut log: ResMut<RecordedEvents>| {
            log.count_changed
                .push((on.entity, on.tag, on.old_count, on.new_count));
        },
    );

    app.add_systems(
        Update,
        |mut reader: MessageReader<GameplayTagChangeMessage>, mut log: ResMut<RecordedEvents>| {
            for msg in reader.read() {
                log.messages.push((msg.entity, msg.change));
            }
        },
    );

    // 方式 1：使用 EntityCommands 批量添加（在单个原子批次中添加 Burn 与 Freeze）。
    let batch_container = {
        let reg = app.world().resource::<GameplayTagRegistry>();
        GameplayTagContainer::from_tags([tags.status_burn, tags.status_freeze], reg)
    };
    app.world_mut()
        .commands()
        .entity(actor)
        .update_gameplay_tag_counts(batch_container, 1);

    app.update();

    let log = app.world().resource::<RecordedEvents>();
    assert!(log.saw_both_tags_in_first_observer);
    assert!(log.added.contains(&(actor, tags.status_burn)));
    assert!(log.added.contains(&(actor, tags.status_freeze)));
    assert!(log.added.contains(&(actor, tags.status)));
    assert_eq!(log.messages.len(), log.count_changed.len());
    assert!(!log.messages.is_empty());

    // 方式 1：使用 EntityCommands 多步事务（原子移除 Burn 并添加 Haste）。
    app.world_mut()
        .commands()
        .entity(actor)
        .apply_gameplay_tag_changes(move |counts, reg, changes| {
            let mut batch = counts.batch(reg, changes);
            batch.update_tag_count(tags.status_burn, -1);
            batch.update_tag_count(tags.status_haste, 1);
            batch.finish();
        });
    app.update();

    let actor_tags = app.world().get::<GameplayTags>(actor).unwrap();
    assert!(!actor_tags.has_tag(tags.status_burn));
    assert!(actor_tags.has_tag(tags.status_freeze));
    assert!(actor_tags.has_tag(tags.status_haste));
    assert_eq!(actor_tags.count(tags.status), 2);
    assert!(
        app.world()
            .resource::<RecordedEvents>()
            .removed
            .contains(&(actor, tags.status_burn))
    );

    // 方式 1：clear_gameplay_tags 清空所有标签并触发移除事件。
    app.world_mut()
        .commands()
        .entity(actor)
        .clear_gameplay_tags();
    app.update();

    let actor_tags = app.world().get::<GameplayTags>(actor).unwrap();
    assert!(actor_tags.is_empty());
    assert!(
        app.world()
            .resource::<RecordedEvents>()
            .removed
            .contains(&(actor, tags.status))
    );
}

#[test]
fn ecs_sync_world_helpers_trigger_cascading_observers_immediately() {
    let mut app = App::new();
    app.add_plugins(GameplayTagPlugin)
        .init_resource::<CombatTags>();

    let tags = *app.world().resource::<CombatTags>();
    let actor = app.world_mut().spawn(GameplayTags::new()).id();

    // 实体级观察者：获得 Freeze 时立即同步授予 Exposed。
    app.world_mut().entity_mut(actor).observe(
        move |on: On<GameplayTagAdded>, mut commands: Commands| {
            if on.tag == tags.status_freeze {
                commands
                    .entity(on.entity)
                    .add_gameplay_tag(tags.status_exposed);
            }
        },
    );

    // 方式 2：同步 World 辅助函数。
    assert!(update_entity_tag_count(
        app.world_mut(),
        actor,
        tags.status_freeze,
        1
    ));

    let owned = app.world().get::<GameplayTags>(actor).unwrap();
    assert!(owned.has_tag(tags.status_freeze));
    assert!(owned.has_tag(tags.status_exposed));
    assert_eq!(owned.count(tags.status), 2);

    // 同步调用 set_entity_tag_count、notify_entity_tag_stack_change 与 clear_entity_gameplay_tags。
    assert!(!set_entity_tag_count(
        app.world_mut(),
        actor,
        tags.status_freeze,
        3
    ));
    assert_eq!(
        app.world()
            .get::<GameplayTags>(actor)
            .unwrap()
            .explicit_count(tags.status_freeze),
        3
    );

    notify_entity_tag_stack_change(app.world_mut(), actor, tags.status_freeze);

    let to_add = {
        let reg = app.world().resource::<GameplayTagRegistry>();
        GameplayTagContainer::from_tag(tags.status_stealth, reg)
    };
    assert!(update_entity_tag_counts(app.world_mut(), actor, &to_add, 1));
    assert!(
        app.world()
            .get::<GameplayTags>(actor)
            .unwrap()
            .has_tag(tags.status_stealth)
    );

    // 多步同步交换事务。
    assert!(apply_entity_tag_changes(
        app.world_mut(),
        actor,
        |counts, reg, changes| {
            let mut batch = counts.batch(reg, changes);
            batch.update_tag_count(tags.status_stealth, -1);
            batch.update_tag_count(tags.status_haste, 1);
            batch.finish();
        }
    ));
    let owned = app.world().get::<GameplayTags>(actor).unwrap();
    assert!(!owned.has_tag(tags.status_stealth));
    assert!(owned.has_tag(tags.status_haste));

    assert!(clear_entity_gameplay_tags(app.world_mut(), actor));
    assert!(app.world().get::<GameplayTags>(actor).unwrap().is_empty());

    // 对缺少 GameplayTags 组件或已销毁的实体安全无操作返回。
    let plain = app.world_mut().spawn_empty().id();
    assert!(!update_entity_tag_count(
        app.world_mut(),
        plain,
        tags.status_burn,
        1
    ));
    app.world_mut().despawn(plain);
    assert!(!update_entity_tag_count(
        app.world_mut(),
        plain,
        tags.status_burn,
        1
    ));
}

#[test]
fn multi_app_isolation_and_app_ext() {
    let mut app_a = App::new();
    app_a
        .add_plugins(GameplayTagPlugin)
        .register_gameplay_tag("Alpha.One")
        .register_gameplay_tags(["Beta.Two", "Gamma.Three"]);

    let mut app_b = App::new();
    app_b
        .add_plugins(GameplayTagPlugin)
        .register_gameplay_tag("Gamma.Three");

    let reg_a = app_a.world().resource::<GameplayTagRegistry>();
    let reg_b = app_b.world().resource::<GameplayTagRegistry>();

    assert!(reg_a.request("Alpha.One").is_some());
    assert!(reg_b.request("Alpha.One").is_none());
    assert_eq!(reg_b.len(), 2); // Gamma + Gamma.Three
    assert_eq!(reg_a.len(), 6);
}
