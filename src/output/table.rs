use tabled::{settings::Style, Table, Tabled};

/// The rendered table as a string. Split from `print_table` so a command that
/// composes several sections (header + rows) can be asserted in a unit test
/// without capturing stdout.
pub fn render_table<T: Tabled>(rows: &[T]) -> String {
    Table::new(rows).with(Style::rounded()).to_string()
}

pub fn render_single_row<T: Tabled>(row: &T) -> String {
    Table::new(std::iter::once(row))
        .with(Style::rounded())
        .to_string()
}

pub fn print_table<T: Tabled>(rows: &[T]) {
    println!("{}", render_table(rows));
}

pub fn print_single_row<T: Tabled>(row: &T) {
    println!("{}", render_single_row(row));
}
