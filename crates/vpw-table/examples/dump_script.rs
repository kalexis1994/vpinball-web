//! Prints a table's script, so a line number in an error message can be read.

fn main() {
    let path = std::env::args()
        .nth(1)
        .expect("usage: dump_script <table.vpx|table.vpw>");
    let bytes = std::fs::read(path).expect("could not read the table");
    let vpx = vpw_table::parse_for_play(&bytes).expect("could not parse the table");
    print!("{}", vpx.gamedata.code.string);
}
