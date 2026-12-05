-- ============================================================================
-- Tests for matrix — 2D matrix type
-- ============================================================================
--
-- These tests cover all public functions of the matrix module:
--   - Constructors: zeros, new_2d, new_1d, new_scalar
--   - Element access: get, set
--   - Arithmetic: add, add_scalar, subtract, scale
--   - Transpose
--   - Dot product (matrix multiplication)
--   - ML03 reductions, element-wise math, shape ops, equality, and factories

package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local M = require("coding_adventures.matrix")
local tb = require("coding_adventures.test_bootstrap")
local Harness, Verdict, Expect = tb.Harness, tb.Verdict, tb.Expect
local expect = Expect.expect

local suite = Harness.Suite.new()

local function test(id, fn)
    suite:add(id, function(ctx)
        fn(ctx)
        return Verdict.pass()
    end)
end

local function near(a, b, tol)
    tol = tol or 1e-10
    return math.abs(a - b) < tol
end

local function mat_equal(A, B, tol)
    if A.rows ~= B.rows or A.cols ~= B.cols then return false end
    for i = 1, A.rows do
        for j = 1, A.cols do
            if not near(A.data[i][j], B.data[i][j], tol) then
                return false
            end
        end
    end
    return true
end

-- ============================================================================
-- Version
-- ============================================================================

test("module/has-version", function()
    expect(M.VERSION).to_be("0.1.0")
end)

-- ============================================================================
-- zeros
-- ============================================================================

test("zeros/correct-dimensions", function()
    local A = M.zeros(3, 4)
    expect(A.rows).to_be(3)
    expect(A.cols).to_be(4)
end)

test("zeros/fills-with-zero", function()
    local A = M.zeros(2, 3)
    for i = 1, 2 do
        for j = 1, 3 do
            expect(near(A.data[i][j], 0.0)).to_be(true)
        end
    end
end)

test("zeros/1x1-zero-matrix", function()
    local A = M.zeros(1, 1)
    expect(A.rows).to_be(1)
    expect(A.cols).to_be(1)
    expect(near(A.data[1][1], 0.0)).to_be(true)
end)

test("zeros/tall-matrix", function()
    local A = M.zeros(5, 2)
    expect(A.rows).to_be(5)
    expect(A.cols).to_be(2)
end)

test("zeros/wide-matrix", function()
    local A = M.zeros(2, 5)
    expect(A.rows).to_be(2)
    expect(A.cols).to_be(5)
end)

-- ============================================================================
-- new_2d
-- ============================================================================

test("new-2d/creates-2x2-from-nested-tables", function()
    local A = M.new_2d({{1, 2}, {3, 4}})
    expect(A.rows).to_be(2)
    expect(A.cols).to_be(2)
    expect(near(A.data[1][1], 1.0)).to_be(true)
    expect(near(A.data[1][2], 2.0)).to_be(true)
    expect(near(A.data[2][1], 3.0)).to_be(true)
    expect(near(A.data[2][2], 4.0)).to_be(true)
end)

test("new-2d/creates-2x3-matrix", function()
    local A = M.new_2d({{1, 2, 3}, {4, 5, 6}})
    expect(A.rows).to_be(2)
    expect(A.cols).to_be(3)
    expect(near(A.data[1][3], 3.0)).to_be(true)
    expect(near(A.data[2][1], 4.0)).to_be(true)
end)

test("new-2d/deep-copies-input", function()
    local src = {{1, 2}, {3, 4}}
    local A = M.new_2d(src)
    src[1][1] = 99
    expect(near(A.data[1][1], 1.0)).to_be(true)
end)

-- ============================================================================
-- new_1d
-- ============================================================================

test("new-1d/creates-row-vector", function()
    local A = M.new_1d({5, 6, 7, 8})
    expect(A.rows).to_be(1)
    expect(A.cols).to_be(4)
    expect(near(A.data[1][1], 5.0)).to_be(true)
    expect(near(A.data[1][4], 8.0)).to_be(true)
end)

test("new-1d/single-element", function()
    local A = M.new_1d({42})
    expect(A.rows).to_be(1)
    expect(A.cols).to_be(1)
    expect(near(A.data[1][1], 42.0)).to_be(true)
end)

-- ============================================================================
-- new_scalar
-- ============================================================================

test("new-scalar/creates-1x1-matrix", function()
    local A = M.new_scalar(3.14)
    expect(A.rows).to_be(1)
    expect(A.cols).to_be(1)
    expect(near(A.data[1][1], 3.14)).to_be(true)
end)

test("new-scalar/works-with-zero", function()
    local A = M.new_scalar(0.0)
    expect(near(A.data[1][1], 0.0)).to_be(true)
end)

test("new-scalar/works-with-negative", function()
    local A = M.new_scalar(-7.5)
    expect(near(A.data[1][1], -7.5)).to_be(true)
end)

-- ============================================================================
-- get and set
-- ============================================================================

test("get-set/get-returns-element", function()
    local A = M.new_2d({{1, 2}, {3, 4}})
    expect(near(M.get(A, 1, 1), 1.0)).to_be(true)
    expect(near(M.get(A, 2, 2), 4.0)).to_be(true)
end)

test("get-set/set-returns-new-matrix-without-mutating", function()
    local A = M.zeros(2, 2)
    local B = M.set(A, 1, 2, 99.0)
    expect(near(M.get(B, 1, 2), 99.0)).to_be(true)
    expect(near(M.get(B, 1, 1), 0.0)).to_be(true)
    expect(near(M.get(A, 1, 2), 0.0)).to_be(true)
end)

test("get-set/immutable-chain-round-trip", function()
    local A = M.zeros(3, 3)
    for i = 1, 3 do
        for j = 1, 3 do
            A = M.set(A, i, j, i * 10 + j)
        end
    end
    for i = 1, 3 do
        for j = 1, 3 do
            expect(near(M.get(A, i, j), i * 10 + j)).to_be(true)
        end
    end
end)

-- ============================================================================
-- add
-- ============================================================================

test("add/2x2-element-wise", function()
    local A = M.new_2d({{1, 2}, {3, 4}})
    local B = M.new_2d({{5, 6}, {7, 8}})
    local C, err = M.add(A, B)
    expect(err).to_be_nil()
    expect(near(C.data[1][1], 6.0)).to_be(true)
    expect(near(C.data[1][2], 8.0)).to_be(true)
    expect(near(C.data[2][1], 10.0)).to_be(true)
    expect(near(C.data[2][2], 12.0)).to_be(true)
end)

test("add/identity-with-zeros", function()
    local A    = M.new_2d({{1, 2}, {3, 4}})
    local zero = M.zeros(2, 2)
    local C, _ = M.add(A, zero)
    expect(mat_equal(C, A)).to_be(true)
end)

test("add/commutative", function()
    local A    = M.new_2d({{1, 2}, {3, 4}})
    local B    = M.new_2d({{9, 8}, {7, 6}})
    local AB, _ = M.add(A, B)
    local BA, _ = M.add(B, A)
    expect(mat_equal(AB, BA)).to_be(true)
end)

test("add/error-on-incompatible-dimensions", function()
    local A = M.zeros(2, 3)
    local B = M.zeros(3, 2)
    local _, err = M.add(A, B)
    expect(err).to_be_defined()
    expect(type(err)).to_be("string")
end)

test("add/1x1-matrices", function()
    local A = M.new_scalar(3.0)
    local B = M.new_scalar(4.0)
    local C, _ = M.add(A, B)
    expect(near(C.data[1][1], 7.0)).to_be(true)
end)

-- ============================================================================
-- add_scalar
-- ============================================================================

test("add-scalar/adds-to-every-element", function()
    local A = M.new_2d({{1, 2}, {3, 4}})
    local B = M.add_scalar(A, 10)
    expect(near(B.data[1][1], 11.0)).to_be(true)
    expect(near(B.data[1][2], 12.0)).to_be(true)
    expect(near(B.data[2][1], 13.0)).to_be(true)
    expect(near(B.data[2][2], 14.0)).to_be(true)
end)

test("add-scalar/adding-zero-is-identity", function()
    local A = M.new_2d({{5, 6}, {7, 8}})
    local B = M.add_scalar(A, 0.0)
    expect(mat_equal(A, B)).to_be(true)
end)

test("add-scalar/negative-scalar", function()
    local A = M.new_2d({{5, 5}, {5, 5}})
    local B = M.add_scalar(A, -3)
    for i = 1, 2 do
        for j = 1, 2 do
            expect(near(B.data[i][j], 2.0)).to_be(true)
        end
    end
end)

test("add-scalar/does-not-mutate-original", function()
    local A = M.new_2d({{1, 2}})
    M.add_scalar(A, 100)
    expect(near(A.data[1][1], 1.0)).to_be(true)
end)

-- ============================================================================
-- subtract
-- ============================================================================

test("subtract/element-wise", function()
    local A = M.new_2d({{5, 6}, {7, 8}})
    local B = M.new_2d({{1, 2}, {3, 4}})
    local C, _ = M.subtract(A, B)
    expect(near(C.data[1][1], 4.0)).to_be(true)
    expect(near(C.data[2][2], 4.0)).to_be(true)
end)

test("subtract/a-minus-a-equals-zeros", function()
    local A    = M.new_2d({{9, 8}, {7, 6}})
    local C, _ = M.subtract(A, A)
    local zero = M.zeros(2, 2)
    expect(mat_equal(C, zero)).to_be(true)
end)

test("subtract/a-minus-zeros-equals-a", function()
    local A    = M.new_2d({{3, 1}, {4, 2}})
    local z    = M.zeros(2, 2)
    local C, _ = M.subtract(A, z)
    expect(mat_equal(C, A)).to_be(true)
end)

test("subtract/error-on-incompatible-dimensions", function()
    local A = M.zeros(2, 2)
    local B = M.zeros(2, 3)
    local _, err = M.subtract(A, B)
    expect(err).to_be_defined()
end)

-- ============================================================================
-- scale
-- ============================================================================

test("scale/multiplies-every-element", function()
    local A = M.new_2d({{1, 2}, {3, 4}})
    local B = M.scale(A, 3.0)
    expect(near(B.data[1][1],  3.0)).to_be(true)
    expect(near(B.data[1][2],  6.0)).to_be(true)
    expect(near(B.data[2][1],  9.0)).to_be(true)
    expect(near(B.data[2][2], 12.0)).to_be(true)
end)

test("scale/by-one-is-identity", function()
    local A = M.new_2d({{7, 8}, {9, 10}})
    local B = M.scale(A, 1.0)
    expect(mat_equal(A, B)).to_be(true)
end)

test("scale/by-zero-yields-zeros", function()
    local A    = M.new_2d({{1, 2}, {3, 4}})
    local B    = M.scale(A, 0.0)
    local zero = M.zeros(2, 2)
    expect(mat_equal(B, zero)).to_be(true)
end)

test("scale/by-minus-one-negates", function()
    local A = M.new_2d({{1, -2}, {3, 0}})
    local B = M.scale(A, -1.0)
    expect(near(B.data[1][1], -1.0)).to_be(true)
    expect(near(B.data[1][2],  2.0)).to_be(true)
    expect(near(B.data[2][1], -3.0)).to_be(true)
    expect(near(B.data[2][2],  0.0)).to_be(true)
end)

test("scale/does-not-mutate-original", function()
    local A = M.new_2d({{5, 5}})
    M.scale(A, 100)
    expect(near(A.data[1][1], 5.0)).to_be(true)
end)

-- ============================================================================
-- transpose
-- ============================================================================

test("transpose/2x3-to-3x2", function()
    local A  = M.new_2d({{1, 2, 3}, {4, 5, 6}})
    local AT = M.transpose(A)
    expect(AT.rows).to_be(3)
    expect(AT.cols).to_be(2)
    expect(near(AT.data[1][1], 1.0)).to_be(true)
    expect(near(AT.data[1][2], 4.0)).to_be(true)
    expect(near(AT.data[2][1], 2.0)).to_be(true)
    expect(near(AT.data[2][2], 5.0)).to_be(true)
    expect(near(AT.data[3][1], 3.0)).to_be(true)
    expect(near(AT.data[3][2], 6.0)).to_be(true)
end)

test("transpose/double-transpose-recovers-original", function()
    local A   = M.new_2d({{1, 2, 3}, {4, 5, 6}})
    local ATA = M.transpose(M.transpose(A))
    expect(mat_equal(A, ATA)).to_be(true)
end)

test("transpose/square-matrix-flips-off-diagonal", function()
    local A  = M.new_2d({{1, 2}, {3, 4}})
    local AT = M.transpose(A)
    expect(near(AT.data[1][2], A.data[2][1])).to_be(true)
    expect(near(AT.data[2][1], A.data[1][2])).to_be(true)
    expect(near(AT.data[1][1], A.data[1][1])).to_be(true)
    expect(near(AT.data[2][2], A.data[2][2])).to_be(true)
end)

test("transpose/row-vector-to-column-vector", function()
    local v  = M.new_1d({1, 2, 3})
    local vT = M.transpose(v)
    expect(vT.rows).to_be(3)
    expect(vT.cols).to_be(1)
    expect(near(vT.data[1][1], 1.0)).to_be(true)
    expect(near(vT.data[2][1], 2.0)).to_be(true)
    expect(near(vT.data[3][1], 3.0)).to_be(true)
end)

test("transpose/1x1-is-itself", function()
    local A  = M.new_scalar(5.0)
    local AT = M.transpose(A)
    expect(mat_equal(A, AT)).to_be(true)
end)

-- ============================================================================
-- dot
-- ============================================================================

test("dot/2x2-times-2x2", function()
    local A = M.new_2d({{1, 2}, {3, 4}})
    local B = M.new_2d({{5, 6}, {7, 8}})
    local C, err = M.dot(A, B)
    expect(err).to_be_nil()
    expect(C.rows).to_be(2)
    expect(C.cols).to_be(2)
    expect(near(C.data[1][1], 19.0)).to_be(true)
    expect(near(C.data[1][2], 22.0)).to_be(true)
    expect(near(C.data[2][1], 43.0)).to_be(true)
    expect(near(C.data[2][2], 50.0)).to_be(true)
end)

test("dot/2x3-times-3x2", function()
    local A = M.new_2d({{1, 2, 3}, {4, 5, 6}})
    local B = M.new_2d({{7, 8}, {9, 10}, {11, 12}})
    local C, err = M.dot(A, B)
    expect(err).to_be_nil()
    expect(C.rows).to_be(2)
    expect(C.cols).to_be(2)
    expect(near(C.data[1][1], 58.0)).to_be(true)
    expect(near(C.data[1][2], 64.0)).to_be(true)
    expect(near(C.data[2][1], 139.0)).to_be(true)
    expect(near(C.data[2][2], 154.0)).to_be(true)
end)

test("dot/identity-left", function()
    local I = M.new_2d({{1, 0}, {0, 1}})
    local A = M.new_2d({{3, 7}, {2, 5}})
    local IA, _ = M.dot(I, A)
    expect(mat_equal(IA, A)).to_be(true)
end)

test("dot/identity-right", function()
    local I  = M.new_2d({{1, 0}, {0, 1}})
    local A  = M.new_2d({{3, 7}, {2, 5}})
    local AI, _ = M.dot(A, I)
    expect(mat_equal(AI, A)).to_be(true)
end)

test("dot/associative", function()
    local A = M.new_2d({{1, 2}, {3, 4}})
    local B = M.new_2d({{5, 0}, {0, 1}})
    local C = M.new_2d({{1, 1}, {1, 1}})
    local AB, _   = M.dot(A, B)
    local ABC1, _ = M.dot(AB, C)
    local BC, _   = M.dot(B, C)
    local ABC2, _ = M.dot(A, BC)
    expect(mat_equal(ABC1, ABC2)).to_be(true)
end)

test("dot/row-times-col-equals-scalar", function()
    local row = M.new_1d({1, 2, 3})
    local col = M.transpose(M.new_1d({4, 5, 6}))
    local C, err = M.dot(row, col)
    expect(err).to_be_nil()
    expect(C.rows).to_be(1)
    expect(C.cols).to_be(1)
    expect(near(C.data[1][1], 32.0)).to_be(true)
end)

test("dot/error-on-mismatched-inner-dimensions", function()
    local A = M.zeros(2, 3)
    local B = M.zeros(2, 2)
    local _, err = M.dot(A, B)
    expect(err).to_be_defined()
    expect(type(err)).to_be("string")
end)

test("dot/scalar-1x1-multiplication", function()
    local a = M.new_scalar(5.0)
    local b = M.new_scalar(7.0)
    local C, err = M.dot(a, b)
    expect(err).to_be_nil()
    expect(near(C.data[1][1], 35.0)).to_be(true)
end)

-- ============================================================================
-- Combined / property tests
-- ============================================================================

test("combined/transpose-distributes-over-addition", function()
    local A = M.new_2d({{1, 2}, {3, 4}})
    local B = M.new_2d({{5, 6}, {7, 8}})
    local AB, _ = M.add(A, B)
    local lhs   = M.transpose(AB)
    local rhs_A = M.transpose(A)
    local rhs_B = M.transpose(B)
    local rhs, _ = M.add(rhs_A, rhs_B)
    expect(mat_equal(lhs, rhs)).to_be(true)
end)

test("combined/scale-distributes-over-addition", function()
    local A    = M.new_2d({{1, 2}, {3, 4}})
    local B    = M.new_2d({{5, 6}, {7, 8}})
    local s    = 3.0
    local AB, _ = M.add(A, B)
    local lhs   = M.scale(AB, s)
    local rhs_A = M.scale(A, s)
    local rhs_B = M.scale(B, s)
    local rhs, _ = M.add(rhs_A, rhs_B)
    expect(mat_equal(lhs, rhs)).to_be(true)
end)

test("combined/subtract-equals-add-negated", function()
    local A    = M.new_2d({{10, 20}, {30, 40}})
    local B    = M.new_2d({{1,  2},  {3,  4}})
    local sub, _ = M.subtract(A, B)
    local negB   = M.scale(B, -1.0)
    local add, _ = M.add(A, negB)
    expect(mat_equal(sub, add)).to_be(true)
end)

-- ============================================================================
-- ML03 Extension Tests: Reductions
-- ============================================================================

test("sum/sums-all-elements", function()
    local A = M.new_2d({{1, 2}, {3, 4}})
    expect(near(M.sum(A), 10.0)).to_be(true)
end)

test("sum/of-zeros-is-zero", function()
    expect(near(M.sum(M.zeros(3, 3)), 0.0)).to_be(true)
end)

test("sum/1x1-equals-element", function()
    expect(near(M.sum(M.new_scalar(7.0)), 7.0)).to_be(true)
end)

test("sum-rows/collapses-rows", function()
    local A = M.new_2d({{1, 2}, {3, 4}})
    local sr = M.sum_rows(A)
    expect(sr.rows).to_be(2)
    expect(sr.cols).to_be(1)
    expect(near(sr.data[1][1], 3.0)).to_be(true)
    expect(near(sr.data[2][1], 7.0)).to_be(true)
end)

test("sum-cols/collapses-cols", function()
    local A = M.new_2d({{1, 2}, {3, 4}})
    local sc = M.sum_cols(A)
    expect(sc.rows).to_be(1)
    expect(sc.cols).to_be(2)
    expect(near(sc.data[1][1], 4.0)).to_be(true)
    expect(near(sc.data[1][2], 6.0)).to_be(true)
end)

test("mean/of-2x2-is-2.5", function()
    local A = M.new_2d({{1, 2}, {3, 4}})
    expect(near(M.mean(A), 2.5)).to_be(true)
end)

test("mean/of-uniform-matrix", function()
    local A = M.new_2d({{5, 5}, {5, 5}})
    expect(near(M.mean(A), 5.0)).to_be(true)
end)

test("min-max/min-of-2x2", function()
    expect(near(M.min(M.new_2d({{1, 2}, {3, 4}})), 1.0)).to_be(true)
end)

test("min-max/max-of-2x2", function()
    expect(near(M.max(M.new_2d({{1, 2}, {3, 4}})), 4.0)).to_be(true)
end)

test("min-max/min-with-negatives", function()
    expect(near(M.min(M.new_2d({{-5, 2}, {3, -1}})), -5.0)).to_be(true)
end)

test("min-max/max-with-negatives", function()
    expect(near(M.max(M.new_2d({{-5, 2}, {3, -1}})), 3.0)).to_be(true)
end)

test("argmin-argmax/argmin-of-2x2", function()
    local r, c = M.argmin(M.new_2d({{1, 2}, {3, 4}}))
    expect(r).to_be(1)
    expect(c).to_be(1)
end)

test("argmin-argmax/argmax-of-2x2", function()
    local r, c = M.argmax(M.new_2d({{1, 2}, {3, 4}}))
    expect(r).to_be(2)
    expect(c).to_be(2)
end)

test("argmin-argmax/argmin-tie-first", function()
    local r, c = M.argmin(M.new_2d({{1, 1}, {2, 3}}))
    expect(r).to_be(1)
    expect(c).to_be(1)
end)

test("argmin-argmax/argmax-tie-first", function()
    local r, c = M.argmax(M.new_2d({{3, 1}, {3, 2}}))
    expect(r).to_be(1)
    expect(c).to_be(1)
end)

-- ============================================================================
-- ML03 Extension Tests: Element-wise math
-- ============================================================================

test("map/doubles-every-element", function()
    local A = M.new_2d({{1, 2}, {3, 4}})
    local B = M.map(A, function(x) return x * 2 end)
    expect(near(B.data[1][1], 2.0)).to_be(true)
    expect(near(B.data[2][2], 8.0)).to_be(true)
end)

test("map/does-not-mutate-original", function()
    local A = M.new_2d({{1, 2}})
    M.map(A, function(x) return x * 100 end)
    expect(near(A.data[1][1], 1.0)).to_be(true)
end)

test("sqrt/element-wise-square-root", function()
    local A = M.new_2d({{4, 9}, {16, 25}})
    local B = M.sqrt(A)
    expect(near(B.data[1][1], 2.0)).to_be(true)
    expect(near(B.data[1][2], 3.0)).to_be(true)
    expect(near(B.data[2][1], 4.0)).to_be(true)
    expect(near(B.data[2][2], 5.0)).to_be(true)
end)

test("abs/element-wise-absolute-value", function()
    local A = M.new_2d({{-1, 2}, {-3, 4}})
    local B = M.abs(A)
    expect(near(B.data[1][1], 1.0)).to_be(true)
    expect(near(B.data[1][2], 2.0)).to_be(true)
    expect(near(B.data[2][1], 3.0)).to_be(true)
    expect(near(B.data[2][2], 4.0)).to_be(true)
end)

test("pow/squares-every-element", function()
    local A = M.new_2d({{1, 2}, {3, 4}})
    local B = M.pow(A, 2.0)
    expect(near(B.data[1][1], 1.0)).to_be(true)
    expect(near(B.data[1][2], 4.0)).to_be(true)
    expect(near(B.data[2][1], 9.0)).to_be(true)
    expect(near(B.data[2][2], 16.0)).to_be(true)
end)

test("pow/sqrt-pow-roundtrip-close", function()
    local A = M.new_2d({{1, 2}, {3, 4}})
    local roundtrip = M.pow(M.sqrt(A), 2.0)
    expect(M.close(A, roundtrip, 1e-9)).to_be(true)
end)

-- ============================================================================
-- ML03 Extension Tests: Shape operations
-- ============================================================================

test("flatten/2x2-to-1x4", function()
    local A = M.new_2d({{1, 2}, {3, 4}})
    local F = M.flatten(A)
    expect(F.rows).to_be(1)
    expect(F.cols).to_be(4)
    expect(near(F.data[1][1], 1.0)).to_be(true)
    expect(near(F.data[1][2], 2.0)).to_be(true)
    expect(near(F.data[1][3], 3.0)).to_be(true)
    expect(near(F.data[1][4], 4.0)).to_be(true)
end)

test("reshape/2x2-to-1x4", function()
    local A = M.new_2d({{1, 2}, {3, 4}})
    local R = M.reshape(A, 1, 4)
    expect(R.rows).to_be(1)
    expect(R.cols).to_be(4)
end)

test("reshape/flatten-then-reshape-roundtrip", function()
    local A = M.new_2d({{1, 2}, {3, 4}})
    local roundtrip = M.reshape(M.flatten(A), A.rows, A.cols)
    expect(M.equals(A, roundtrip)).to_be(true)
end)

test("reshape/errors-on-incompatible-shape", function()
    local A = M.new_2d({{1, 2}, {3, 4}})
    expect(function() M.reshape(A, 3, 3) end).to_throw()
end)

test("row-col/row-1-extracts-first-row", function()
    local A = M.new_2d({{1, 2, 3}, {4, 5, 6}})
    local r = M.row(A, 1)
    expect(r.rows).to_be(1)
    expect(r.cols).to_be(3)
    expect(near(r.data[1][1], 1.0)).to_be(true)
    expect(near(r.data[1][3], 3.0)).to_be(true)
end)

test("row-col/col-2-extracts-second-column", function()
    local A = M.new_2d({{1, 2, 3}, {4, 5, 6}})
    local c = M.col(A, 2)
    expect(c.rows).to_be(2)
    expect(c.cols).to_be(1)
    expect(near(c.data[1][1], 2.0)).to_be(true)
    expect(near(c.data[2][1], 5.0)).to_be(true)
end)

test("row-col/row-out-of-bounds-errors", function()
    local A = M.new_2d({{1, 2}})
    expect(function() M.row(A, 3) end).to_throw()
end)

test("row-col/col-out-of-bounds-errors", function()
    local A = M.new_2d({{1, 2}})
    expect(function() M.col(A, 3) end).to_throw()
end)

test("slice/1-3-1-2-extracts-first-column", function()
    local A = M.new_2d({{1, 2}, {3, 4}})
    local S = M.slice(A, 1, 3, 1, 2)
    expect(S.rows).to_be(2)
    expect(S.cols).to_be(1)
    expect(near(S.data[1][1], 1.0)).to_be(true)
    expect(near(S.data[2][1], 3.0)).to_be(true)
end)

test("slice/full-matrix-equals-original", function()
    local A = M.new_2d({{1, 2}, {3, 4}})
    local S = M.slice(A, 1, 3, 1, 3)
    expect(M.equals(A, S)).to_be(true)
end)

test("slice/1-2-1-4-on-2x3-gets-first-row", function()
    local A = M.new_2d({{1, 2, 3}, {4, 5, 6}})
    local S = M.slice(A, 1, 2, 1, 4)
    expect(S.rows).to_be(1)
    expect(S.cols).to_be(3)
    expect(near(S.data[1][1], 1.0)).to_be(true)
    expect(near(S.data[1][3], 3.0)).to_be(true)
end)

-- ============================================================================
-- ML03 Extension Tests: Equality and comparison
-- ============================================================================

test("equals/equal-matrices", function()
    local A = M.new_2d({{1, 2}, {3, 4}})
    local B = M.new_2d({{1, 2}, {3, 4}})
    expect(M.equals(A, B)).to_be(true)
end)

test("equals/different-matrices", function()
    local A = M.new_2d({{1, 2}, {3, 4}})
    local B = M.new_2d({{1, 2}, {3, 5}})
    expect(M.equals(A, B)).to_be(false)
end)

test("equals/different-shapes", function()
    local A = M.new_2d({{1, 2}})
    local B = M.new_2d({{1}, {2}})
    expect(M.equals(A, B)).to_be(false)
end)

test("close/within-tolerance", function()
    local A = M.new_2d({{1.0, 2.0}})
    local B = M.new_2d({{1.0 + 1e-10, 2.0 - 1e-10}})
    expect(M.close(A, B, 1e-9)).to_be(true)
end)

test("close/outside-tolerance", function()
    local A = M.new_2d({{1.0, 2.0}})
    local B = M.new_2d({{1.1, 2.0}})
    expect(M.close(A, B, 1e-9)).to_be(false)
end)

test("close/sqrt-then-pow-roundtrip", function()
    local A = M.new_2d({{1, 2}, {3, 4}})
    expect(M.close(A, M.pow(M.sqrt(A), 2.0), 1e-9)).to_be(true)
end)

-- ============================================================================
-- ML03 Extension Tests: Factory methods
-- ============================================================================

test("identity/creates-3x3-identity", function()
    local I = M.identity(3)
    expect(I.rows).to_be(3)
    expect(I.cols).to_be(3)
    for i = 1, 3 do
        for j = 1, 3 do
            local expected = (i == j) and 1.0 or 0.0
            expect(near(I.data[i][j], expected)).to_be(true)
        end
    end
end)

test("identity/dot-m-equals-m", function()
    local I = M.identity(3)
    local A = M.new_2d({{1, 2}, {3, 4}, {5, 6}})
    local IA, err = M.dot(I, A)
    expect(err).to_be_nil()
    expect(M.equals(IA, A)).to_be(true)
end)

test("identity/1x1-is-1", function()
    local I = M.identity(1)
    expect(near(I.data[1][1], 1.0)).to_be(true)
end)

test("from-diagonal/2-and-3", function()
    local D = M.from_diagonal({2, 3})
    expect(D.rows).to_be(2)
    expect(D.cols).to_be(2)
    expect(near(D.data[1][1], 2.0)).to_be(true)
    expect(near(D.data[1][2], 0.0)).to_be(true)
    expect(near(D.data[2][1], 0.0)).to_be(true)
    expect(near(D.data[2][2], 3.0)).to_be(true)
end)

test("from-diagonal/ones-equals-identity-3", function()
    expect(M.equals(M.from_diagonal({1, 1, 1}), M.identity(3))).to_be(true)
end)

-- ============================================================================
-- ML03 Parity test vectors (same across all 9 languages)
-- ============================================================================

test("parity/sum-and-mean", function()
    local A = M.new_2d({{1, 2}, {3, 4}})
    expect(near(M.sum(A), 10.0)).to_be(true)
    expect(near(M.mean(A), 2.5)).to_be(true)
end)

test("parity/sum-rows-and-sum-cols", function()
    local A = M.new_2d({{1, 2}, {3, 4}})
    local sr = M.sum_rows(A)
    local sc = M.sum_cols(A)
    expect(near(sr.data[1][1], 3.0)).to_be(true)
    expect(near(sr.data[2][1], 7.0)).to_be(true)
    expect(near(sc.data[1][1], 4.0)).to_be(true)
    expect(near(sc.data[1][2], 6.0)).to_be(true)
end)

test("parity/identity-dot-m", function()
    local I = M.identity(3)
    local A = M.new_2d({{1, 2, 3}, {4, 5, 6}, {7, 8, 9}})
    local IA, err = M.dot(I, A)
    expect(err).to_be_nil()
    expect(M.equals(IA, A)).to_be(true)
end)

test("parity/flatten-reshape-roundtrip", function()
    local A = M.new_2d({{1, 2}, {3, 4}})
    expect(M.equals(M.reshape(M.flatten(A), A.rows, A.cols), A)).to_be(true)
end)

test("parity/close-after-sqrt-pow-roundtrip", function()
    local A = M.new_2d({{1, 2}, {3, 4}})
    expect(M.close(A, M.pow(M.sqrt(A), 2.0), 1e-9)).to_be(true)
end)

test("parity/get-1-1-is-1-based", function()
    local A = M.new_2d({{1, 2}, {3, 4}})
    expect(near(M.get(A, 1, 1), 1.0)).to_be(true)
end)

test("parity/argmax-is-1-based", function()
    local r, c = M.argmax(M.new_2d({{1, 2}, {3, 4}}))
    expect(r).to_be(2)
    expect(c).to_be(2)
end)

test("parity/slice-1-3-1-2", function()
    local A = M.new_2d({{1, 2}, {3, 4}})
    local S = M.slice(A, 1, 3, 1, 2)
    expect(S.rows).to_be(2)
    expect(S.cols).to_be(1)
    expect(near(S.data[1][1], 1.0)).to_be(true)
    expect(near(S.data[2][1], 3.0)).to_be(true)
end)

os.exit(Harness.run_main(suite), true)
