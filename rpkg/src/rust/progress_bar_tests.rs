//! Options of `RTxtProgressBarBuilder` (`utils::txtProgressBar()` from Rust),
//! compared with R's own bar in `tests/testthat/test-progress-bar.R`.

use miniextendr_api::miniextendr;
use miniextendr_api::txt_progress_bar::RTxtProgressBar;

/// Draw a bar from 0 to 4 that starts at `initial`, set it to 4 and close it.
/// @param style 1, 2 or 3.
/// @param char Fill character.
/// @param initial Initial value.
/// @param width Width in characters; `NULL` keeps R's default.
/// @return The bar's value when it was built and after the update.
#[miniextendr]
pub fn progress_bar_draw(
    style: i32,
    char: &str,
    initial: f64,
    width: Option<u32>,
) -> Result<Vec<f64>, String> {
    let mut builder = RTxtProgressBar::builder(0.0, 4.0)
        .style(u8::try_from(style).map_err(|e| e.to_string())?)
        .char(char)
        .initial(initial);
    if let Some(width) = width {
        builder = builder.width(width);
    }
    let bar = builder.build();
    let start = bar.get()?;
    bar.set(4.0)?;
    let end = bar.get()?;
    bar.close()?;
    Ok(vec![start, end])
}

/// Draw a full bar whose width follows the console, after a fixed width.
/// @param style 1, 2 or 3.
#[miniextendr]
pub fn progress_bar_console_width(style: i32) -> Result<(), String> {
    let bar = RTxtProgressBar::builder(0.0, 1.0)
        .style(u8::try_from(style).map_err(|e| e.to_string())?)
        .width(5)
        .width_auto()
        .build();
    bar.set(1.0)?;
    bar.close()
}
