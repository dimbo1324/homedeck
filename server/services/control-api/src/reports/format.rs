//! Numbers as the owner reads them in the bot's messages (Russian): a decimal comma, `ГБ`.

const UNITS: [&str; 5] = ["Б", "КБ", "МБ", "ГБ", "ТБ"];

pub(crate) fn bytes_ru(bytes: u64) -> String {
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        return format!("{bytes} {}", UNITS[0]);
    }
    format!("{} {}", one_decimal(value), UNITS[unit])
}

pub(crate) fn percent_ru(percent: f64) -> String {
    format!("{} %", one_decimal(percent))
}

fn one_decimal(value: f64) -> String {
    format!("{value:.1}").replace('.', ",")
}

#[cfg(test)]
mod tests;
