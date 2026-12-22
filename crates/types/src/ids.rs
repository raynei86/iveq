//! Structural IDs. Numbers are zero-padded to a *minimum* width, so IDs must
//! never be used for sorting; every table has an `ordinal` column for that.

/// `ch01`. `ch00` is reserved for titles, contents labels and metadata.
pub fn chapter_id(chapter: u32) -> String {
    format!("ch{chapter:02}")
}

/// `ch01_c00`; chunks count from zero.
pub fn chunk_id(chapter: u32, chunk: u32) -> String {
    format!("ch{chapter:02}_c{chunk:02}")
}

/// `ch01_p001`; paragraphs count from one.
pub fn paragraph_id(chapter: u32, paragraph: u32) -> String {
    format!("ch{chapter:02}_p{paragraph:03}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_pad_then_grow() {
        assert_eq!(chapter_id(1), "ch01");
        assert_eq!(chunk_id(1, 0), "ch01_c00");
        assert_eq!(paragraph_id(1, 1), "ch01_p001");
        assert_eq!(paragraph_id(1200, 1000), "ch1200_p1000");
    }
}
