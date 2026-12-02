use crate::mob_hit::HitMob;
use crate::select::{DeadPlayers, SelectionBuffers, select};
use crate::set::{VanillaCommands, VanillaContext};
use bevy_ecs::prelude::*;
use mcrs_command::{ArgumentHandle, BuildError, FloatArgument, NodeId};
use mcrs_minecraft_command::{CommandLevel, PermissionCheck};
use mcrs_minecraft_command_argument::ResourceArgument;
use mcrs_minecraft_command_argument_entity::{Candidate, EntityArgument};
use mcrs_minecraft_command_engine::{
    Call, CommandFailure, CommandOutput, CommandRegistrar, CommandResult, EffectQueue, Feedback,
};
use mcrs_minecraft_damage::{
    DamageSource, DamageTypeRules, Defence, Hit, HitOutcome, HurtRules, Vitals, preview,
};
use mcrs_minecraft_resource::{ResourceLocation, rl};
use mcrs_minecraft_text::Text;

const DAMAGE_TYPE: ResourceLocation<'static> = rl!("minecraft:damage_type");

#[derive(Clone, Copy)]
pub(crate) struct DamageCommand {
    target: ArgumentHandle<EntityArgument>,
    amount: ArgumentHandle<FloatArgument>,
    damage_type: ArgumentHandle<ResourceArgument>,
}

pub(crate) fn build(
    registrar: &mut CommandRegistrar<'_, VanillaCommands, ()>,
) -> Result<DamageCommand, BuildError> {
    let damage = registrar
        .literal(NodeId::ROOT, "damage")
        .requires(PermissionCheck::Require(CommandLevel::Gamemasters))
        .id()?;
    let target = registrar
        .arg(damage, "target", EntityArgument::ONE_ENTITY)
        .id()?;
    let amount = registrar
        .arg(
            target,
            "amount",
            FloatArgument {
                min: 0.0,
                max: f32::MAX,
            },
        )
        .runs(())
        .id()?;
    let damage_type = registrar
        .arg(
            amount,
            "damageType",
            ResourceArgument {
                registry: DAMAGE_TYPE,
            },
        )
        .runs(())
        .id()?;
    Ok(DamageCommand {
        target,
        amount,
        damage_type,
    })
}

pub(crate) fn damage_type_id(
    context: &VanillaContext,
    name: ResourceLocation<'_>,
) -> Result<u32, CommandFailure> {
    context
        .lookup()
        .registry_lookup()
        .names(DAMAGE_TYPE)
        .iter()
        .position(|entry| *entry == name)
        .and_then(|index| u32::try_from(index).ok())
        .ok_or_else(CommandFailure::failed)
}

pub(crate) fn run(
    In(call): In<Call<(), DamageCommand>>,
    context: VanillaContext,
    mut output: CommandOutput,
    mut hits: ResMut<EffectQueue<HitMob>>,
    living: Query<(&Vitals, Option<&Defence>)>,
    types: Option<Res<DamageTypeRules>>,
    mut found: Local<SelectionBuffers>,
) -> CommandResult {
    let command = call.command;
    let amount = context.arg(&call.invocation, command.amount)?;
    let damage_type = match context.opt(&call.invocation, command.damage_type)? {
        Some(name) => damage_type_id(&context, name)?,
        None => damage_type_id(&context, rl!("minecraft:generic"))?,
    };
    found.with(|targets| {
        select(
            &context,
            &call.invocation,
            command.target,
            DeadPlayers::Skip,
            targets,
        )?;
        let view = targets
            .first()
            .ok_or_else(|| CommandFailure::translate("argument.entity.notfound.entity", vec![]))?;
        let Some((target, vitals, defence)) = view
            .entity()
            .filter(|_| view.alive())
            .and_then(|entity| {
                let (vitals, defence) = living.get(entity).ok()?;
                Some((entity, vitals, defence.copied().unwrap_or_default()))
            })
            .filter(|(_, vitals, _)| vitals.is_alive())
        else {
            return Err(CommandFailure::translate(
                "commands.damage.invulnerable",
                vec![],
            ));
        };
        let hit = Hit::new(amount, DamageSource::of(damage_type));
        output.effect(&mut hits, HitMob { target, hit });
        let no_rules = DamageTypeRules::default();
        let report = preview(
            vitals,
            &defence,
            types.as_deref().unwrap_or(&no_rules),
            &HurtRules::default(),
            hit,
        );
        if report.outcome == HitOutcome::Rejected {
            return Err(CommandFailure::translate(
                "commands.damage.invulnerable",
                vec![],
            ));
        }
        output.success(
            &call.invocation,
            Text::translate_args(
                "commands.damage.success",
                vec![amount.into(), view.display_name().into()],
            ),
            Feedback::SourceAndOperators,
        );
        Ok(1)
    })
}
