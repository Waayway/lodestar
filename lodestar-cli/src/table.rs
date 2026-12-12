use std::io::Write;

/// Writes `head` and `rows` as left-aligned columns separated by two spaces. `head`'s length
/// decides the column count; every row must have the same length (a column that is only
/// sometimes shown, like `status`'s REPO column, is a decision the caller makes before
/// building `rows`, not something this function varies).
pub(crate) fn write_table(
    out: &mut impl Write,
    head: &[&str],
    rows: &[Vec<String>],
) -> std::io::Result<()> {
    let mut widths: Vec<usize> = head.iter().map(|cell| cell.len()).collect();
    for row in rows {
        for (index, cell) in row.iter().enumerate() {
            widths[index] = widths[index].max(cell.chars().count());
        }
    }
    let line = |cells: &[&str]| {
        cells
            .iter()
            .enumerate()
            .map(|(index, cell)| format!("{cell:<width$}", width = widths[index]))
            .collect::<Vec<_>>()
            .join("  ")
    };
    writeln!(out, "{}", line(head).trim_end())?;
    for row in rows {
        let cells: Vec<&str> = row.iter().map(String::as_str).collect();
        writeln!(out, "{}", line(&cells).trim_end())?;
    }
    Ok(())
}
