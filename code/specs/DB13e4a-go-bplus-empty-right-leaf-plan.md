# DB13e4a — Remove an empty right leaf from its parent

Keep the preceding sibling and extend its interval across the empty
leaf's range. Remove the empty leaf's parent edge and skip its address
in the forward leaf chain. The plan returns a retired ID, which a
later package will qualify for reuse.
[Leaf deletion](DB13e2-go-bplus-path-delete-plan.md) · [Whole-tree checks](DB13d1-go-bplus-image-validation.md)

Add the pure Go package `storage-bplus-empty-right-leaf-plan`.

```go
type Result struct {
    RetiredPage int64
    Images      []storagewalpreparecommit.PageImage
}

func Remove(parentID, leftID, rightID int64, rightOrdinal int, parentImage, leftImage, rightImage []byte) (Result, error)
```

Check the three IDs for the portable page range and distinct values.
Use `ErrPageID` and `ErrPageAlias` respectively. Require the three
images to have the parent width with `ErrPageWidth`. Decode the
parent and preserve its typed image error. The right child's ordinal
is at least one and at most the separator count. Use `ErrRightOrdinal`
for any other value. Its cited child and the immediately preceding
child must match `rightID` and `leftID`, using `ErrSiblingRoute` on
mismatch.

Decode the left leaf, then the right, and preserve each exact error.
The right leaf has zero entries. Use `ErrRightNotEmpty` otherwise.
The left leaf's forward link names the right page. The right leaf's
forward link can terminate or name a different leaf outside the supplied
three pages. Use `ErrSiblingLink` on a mismatch. The left keys remain
inside their original local interval, checking the preceding separator
when present and the boundary of the empty right leaf. Use
`ErrSiblingRange` for an out-of-interval key.

Encode the original left entries at the same width with the right
leaf's successor. Remove exactly the parent separator that named the
right child, preserving its other keys and edges. Return the two owned
images in left-then-parent order and the right ID. A parent with one
remaining child stays valid at this layer. Refusals return the zero
result and preserve all input bytes. The caller supplies a stable
capture from an admitted whole tree before using the plan to retire
anything. The editor produces two images and a retired ID.

Compare exact images and routes with a separate serializer over all
adjacent ordinal pairs in small parents. Reapply the plan to a complete
valid tree and check reachability, leaf depth, and forward leaf order.
Exercise the last-leaf sentinel, portable IDs, alias and malformed
images, typed refusal precedence and input ownership. Run both lists,
race, vet, guided inputs and clean controls for retaining the retired
link and removing the wrong separator.

## Local verification

The implementation in `19c375b92a6` matched 368 independent image
decisions across two to six leaves, every adjacent ordinal, six widths
and portable IDs. Reapplying the updates yielded the expected reachable
pages and leaf order. Both command lists reached 93.9% statement
coverage. Race, vet, tidy, 32-bit execution, 100,000 guided inputs and
both named mutation controls passed. The graph comparison preserved
6,063 existing package rows and 6,062 existing Linux recipes. The new
package adds 20 resolved dependency edges per platform.
