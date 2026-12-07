use bevy::prelude::*;
use bevy_gameplay_tag::prelude::*;
use bevy_inspector_egui::{bevy_egui::EguiPlugin, quick::WorldInspectorPlugin};

define_gameplay_tags! {
    /// 示例使用的强类型 GameplayTag 句柄集合。
    struct DemoTags {
        status: "Status",
        damaged: "Status.Damaged" => "受伤状态",
        buff_strength: "Buff.Strength" => "力量增益",
    }
}

fn main() {
    App::new()
        .add_plugins(DefaultPlugins)
        .add_plugins(EguiPlugin::default())
        .add_plugins(WorldInspectorPlugin::new())
        .add_plugins(GameplayTagPlugin)
        .register_gameplay_tags_from_json_file("examples/tag_data.json")
        .init_resource::<DemoTags>()
        .add_systems(Startup, (setup, print_controls).chain())
        .add_systems(
            Update,
            (apply_damage_system, apply_buff_system, display_tag_counts),
        )
        .run();
}

fn print_controls() {
    info!("=== 按键说明 ===");
    info!("  Space  — 给 Player 添加 1 层 Status.Damaged");
    info!("  B      — 将 Player 的 Buff.Strength 设置为 3 层");
    info!("  R      — 减少 1 层 Buff.Strength");
    info!("  C      — 清空 Player 的所有标签");
    info!("  I      — 打印当前标签计数");
    info!("================");
}

fn setup(mut commands: Commands) {
    let player = commands
        .spawn((Name::new("Player"), GameplayTags::new()))
        .id();
    commands
        .entity(player)
        .observe(on_player_tag_added)
        .observe(on_player_tag_removed)
        .observe(on_player_tag_count_changed);

    let enemy = commands
        .spawn((Name::new("Enemy"), GameplayTags::new()))
        .id();
    commands.entity(enemy).observe(on_enemy_tag_added);

    commands.spawn((
        Name::new("Camera"),
        Camera3d::default(),
        Transform::from_xyz(-2.0, 2.5, 5.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
}

fn on_player_tag_added(
    on: On<GameplayTagAdded>,
    query: Query<&Name>,
    registry: Res<GameplayTagRegistry>,
) {
    if let Ok(name) = query.get(on.entity) {
        let tag_name = registry.name(on.tag).unwrap_or("<unknown>");
        info!("{name} 获得新标签: {tag_name}");
    }
}

fn on_player_tag_removed(
    on: On<GameplayTagRemoved>,
    query: Query<&Name>,
    registry: Res<GameplayTagRegistry>,
) {
    if let Ok(name) = query.get(on.entity) {
        let tag_name = registry.name(on.tag).unwrap_or("<unknown>");
        info!("{name} 失去标签: {tag_name}");
    }
}

fn on_player_tag_count_changed(
    on: On<GameplayTagCountChanged>,
    query: Query<&Name>,
    registry: Res<GameplayTagRegistry>,
) {
    if let Ok(name) = query.get(on.entity) {
        let tag_name = registry.name(on.tag).unwrap_or("<unknown>");
        info!(
            "{name} 标签 {tag_name} 计数变更: {} -> {}",
            on.old_count, on.new_count
        );
    }
}

fn on_enemy_tag_added(
    on: On<GameplayTagAdded>,
    query: Query<&Name>,
    registry: Res<GameplayTagRegistry>,
) {
    if let Ok(name) = query.get(on.entity) {
        let tag_name = registry.name(on.tag).unwrap_or("<unknown>");
        info!("敌人 {name} 获得标签: {tag_name}");
    }
}

fn apply_damage_system(
    query: Query<(Entity, &Name), With<GameplayTags>>,
    tags: Res<DemoTags>,
    mut commands: Commands,
    keyboard: Res<ButtonInput<KeyCode>>,
) {
    if keyboard.just_pressed(KeyCode::Space) {
        for (entity, name) in &query {
            if name.as_str() == "Player" {
                info!("玩家受到伤害!");
                commands.entity(entity).add_gameplay_tag(tags.damaged);
            }
        }
    }
}

fn apply_buff_system(
    query: Query<(Entity, &Name, &GameplayTags)>,
    tags: Res<DemoTags>,
    mut commands: Commands,
    keyboard: Res<ButtonInput<KeyCode>>,
) {
    if keyboard.just_pressed(KeyCode::KeyB) {
        for (entity, name, _) in &query {
            if name.as_str() == "Player" {
                info!("玩家获得力量增益 (3 层)!");
                commands
                    .entity(entity)
                    .set_gameplay_tag_count(tags.buff_strength, 3);
            }
        }
    }

    if keyboard.just_pressed(KeyCode::KeyR) {
        for (entity, name, owned_tags) in &query {
            if name.as_str() == "Player" {
                let current_count = owned_tags.count(tags.buff_strength);
                if current_count > 0 {
                    info!("移除 1 层力量增益，当前: {current_count}");
                    commands
                        .entity(entity)
                        .remove_gameplay_tag(tags.buff_strength);
                }
            }
        }
    }

    if keyboard.just_pressed(KeyCode::KeyC) {
        for (entity, name, _) in &query {
            if name.as_str() == "Player" {
                info!("清空玩家所有标签!");
                commands.entity(entity).clear_gameplay_tags();
            }
        }
    }
}

fn display_tag_counts(
    query: Query<(&Name, &GameplayTags)>,
    tags: Res<DemoTags>,
    keyboard: Res<ButtonInput<KeyCode>>,
) {
    if keyboard.just_pressed(KeyCode::KeyI) {
        info!("=== 标签计数信息 ===");
        for (name, owned_tags) in &query {
            info!("实体: {name}");
            info!("  Status 聚合层数: {}", owned_tags.count(tags.status));
            info!("  受伤层数: {}", owned_tags.count(tags.damaged));
            info!("  增益层数: {}", owned_tags.count(tags.buff_strength));
            if owned_tags.has_tag(tags.damaged) {
                info!("  当前处于受伤状态");
            }
        }
    }
}
