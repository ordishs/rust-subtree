/// Returns the smallest power of two that is greater than or equal to the
/// given number. Returns 1 for 0, matching go-subtree's `CeilPowerOfTwo`
/// behavior for non-positive input.
pub fn ceil_power_of_two(num: usize) -> usize {
    if num == 0 {
        return 1;
    }

    1 << ceil_log2(num)
}

/// Returns true if the given number is a power of two. Returns false for 0,
/// matching go-subtree's `IsPowerOfTwo` behavior for non-positive input.
pub fn is_power_of_two(num: usize) -> bool {
    if num == 0 {
        return false;
    }

    (num & (num - 1)) == 0
}

/// Returns the next highest power of two from a given number if it is not
/// already a power of two. Matches go-subtree's `NextPowerOfTwo`, including
/// returning 0 for 0 (Go: `0 & -1 == 0`, so 0 is treated as already a power
/// of two).
pub fn next_power_of_two(n: usize) -> usize {
    if n & n.wrapping_sub(1) == 0 {
        return n;
    }

    1 << ceil_log2(n)
}

/// Finds the next power of 2 that is less than or equal to x. Returns 0 for 0,
/// matching go-subtree's `NextLowerPowerOfTwo`.
pub fn next_lower_power_of_two(x: usize) -> usize {
    if x == 0 {
        return 0;
    }

    1 << (bits_len(x) - 1)
}

/// The number of bits required to represent x; bits_len(0) == 0.
/// The equivalent of Go's `bits.Len`.
pub(crate) fn bits_len(x: usize) -> u32 {
    usize::BITS - x.leading_zeros()
}

/// ceil(log2(n)) computed exactly with integer arithmetic, the equivalent of
/// go-subtree's `math.Ceil(math.Log2(float64(n)))` for n >= 1 (returns 0 for
/// n <= 1).
pub(crate) fn ceil_log2(n: usize) -> u32 {
    if n <= 1 {
        return 0;
    }

    bits_len(n - 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Ported from power_of_two_test.go
    #[test]
    fn test_ceil_power_of_two() {
        assert_eq!(ceil_power_of_two(0), 1);
        assert_eq!(ceil_power_of_two(1), 1);
        assert_eq!(ceil_power_of_two(2), 2);
        assert_eq!(ceil_power_of_two(3), 4);
        assert_eq!(ceil_power_of_two(4), 4);
        assert_eq!(ceil_power_of_two(5), 8);
        assert_eq!(ceil_power_of_two(1023), 1024);
        assert_eq!(ceil_power_of_two(1024), 1024);
        assert_eq!(ceil_power_of_two(1025), 2048);
    }

    #[test]
    fn test_is_power_of_two() {
        assert!(!is_power_of_two(0));
        assert!(is_power_of_two(1));
        assert!(is_power_of_two(2));
        assert!(!is_power_of_two(3));
        assert!(is_power_of_two(4));
        assert!(is_power_of_two(1024));
        assert!(!is_power_of_two(1025));
    }

    #[test]
    fn test_next_power_of_two() {
        assert_eq!(next_power_of_two(0), 0);
        assert_eq!(next_power_of_two(1), 1);
        assert_eq!(next_power_of_two(2), 2);
        assert_eq!(next_power_of_two(3), 4);
        assert_eq!(next_power_of_two(5), 8);
        assert_eq!(next_power_of_two(1024), 1024);
        assert_eq!(next_power_of_two(1025), 2048);
    }

    #[test]
    fn test_next_lower_power_of_two() {
        assert_eq!(next_lower_power_of_two(0), 0);
        assert_eq!(next_lower_power_of_two(1), 1);
        assert_eq!(next_lower_power_of_two(2), 2);
        assert_eq!(next_lower_power_of_two(3), 2);
        assert_eq!(next_lower_power_of_two(4), 4);
        assert_eq!(next_lower_power_of_two(1023), 512);
        assert_eq!(next_lower_power_of_two(1024), 1024);
        assert_eq!(next_lower_power_of_two(1025), 1024);
    }

    #[test]
    fn test_ceil_log2() {
        assert_eq!(ceil_log2(0), 0);
        assert_eq!(ceil_log2(1), 0);
        assert_eq!(ceil_log2(2), 1);
        assert_eq!(ceil_log2(3), 2);
        assert_eq!(ceil_log2(4), 2);
        assert_eq!(ceil_log2(5), 3);
        assert_eq!(ceil_log2(1 << 20), 20);
        assert_eq!(ceil_log2((1 << 20) + 1), 21);
    }
}
