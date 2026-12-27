use facet_policy::next::{Successors, Next};

#[unsafe(no_mangle)]
extern "C" fn facet_next_after(successors: &Successors) -> Next { successors.after() }

#[unsafe(no_mangle)]
extern "C" fn facet_next_arriving(successors: &Successors) -> Next { successors.arriving() }
