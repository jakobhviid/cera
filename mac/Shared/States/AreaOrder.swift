// The rule of moving between a window's areas by Tab (DESIGN.md, "Moving between the areas"; docs/design/mac-revamp.md):
// pure, so mac/check.py checks it alone (mac/Tests/AreasChecks.swift). Areas.swift applies it to a window.

/// Which area Tab or Shift+Tab gives the focus to.
enum AreaOrder {
    /// The index of the area to focus, or none to stay. `inSight`: the window's areas in their order, whether each is in
    /// sight (an area hidden or folded away is skipped); `current`: the area the focus is in; `last`: the one it was last
    /// in, for the focus outside every area (on a toolbar's button, reached by its key or the pointer), from which Tab
    /// goes to the area after it. With no area in sight but the current one, the focus stays.
    static func next(inSight: [Bool], current: Int?, last: Int?, forward: Bool) -> Int? {
        let count = inSight.count
        guard count > 0 else { return nil }
        let step = forward ? 1 : count - 1
        let from: Int
        if let current, inSight.indices.contains(current) {
            from = current
        } else if let last, inSight.indices.contains(last) {
            from = last
        } else {
            // Nothing before: the first area in sight, or the last going back.
            let order = forward ? Array(0..<count) : Array((0..<count).reversed())
            return order.first { inSight[$0] }
        }
        var at = (from + step) % count
        while at != from {
            if inSight[at] { return at }
            at = (at + step) % count
        }
        // Round again to where it began: the focus outside the areas comes back to the one it was last in.
        return current == nil && inSight[from] ? from : nil
    }
}
