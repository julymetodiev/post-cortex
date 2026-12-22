// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! What a tokenizer's encoding becomes on its way into a model.

/// A model's `i64` input of `len` tokens from an encoding's `values`: the
/// tokenizer leaves out a list whose every value is `constant` (the
/// attention mask of a text without padding, the types of a single text).
pub fn column(values: Option<&[u8]>, constant: u8, len: usize) -> Vec<i64> {
    match values {
        Some(values) => values.iter().take(len).map(|&v| i64::from(v)).collect(),
        None => vec![i64::from(constant); len],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_left_out_is_its_constant() {
        assert_eq!(column(None, 1, 3), [1, 1, 1]);
        assert_eq!(column(Some(&[1, 1, 0, 0]), 1, 3), [1, 1, 0]);
    }
}
