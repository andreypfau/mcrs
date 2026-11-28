use bevy_ecs::message::{MessageReader, MessageWriter};
use bevy_ecs::system::{Res, ResMut};
use mcrs_minecraft_simulation::GameTick;

use crate::block_simulation::BlockSimulation;
use crate::column_ticks_answer::ColumnTicksAnswer;
use crate::column_ticks_ask::{ColumnTicksAsk, TickHandoff};
use crate::coordinator::clock::GameTime;

#[cfg_attr(
    mcrs_lint,
    expect(
        mcrs::alloc_in_tick,
        reason = "runs only for a column that cools or is saved in this tick, and the ticks move into the column store"
    )
)]
#[cfg_attr(mcrs_lint, mcrs::alloc_sites(5))]
pub(crate) fn hand_over_column_ticks(
    mut asks: MessageReader<ColumnTicksAsk>,
    mut simulation: ResMut<BlockSimulation>,
    mut answers: MessageWriter<ColumnTicksAnswer>,
    time: Res<GameTime>,
) {
    let now = GameTick(time.0);
    for ask in asks.read() {
        let rows = ask.rows.clone();
        let taken = match ask.handoff {
            TickHandoff::Copy => simulation.copy_column(ask.column, rows, now),
            TickHandoff::Take => simulation.take_column(ask.column, rows, now),
        };
        answers.write(ColumnTicksAnswer {
            column: ask.column,
            taken,
        });
    }
}
