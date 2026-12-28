; A counterexample would be a mismatch between the runtime's count guard
; and the exact signed size bound, or an accepted index whose entire element
; is outside the allocation. All four ABI widths are covered by the shift.
(set-logic QF_BV)
(declare-const count (_ BitVec 64))
(declare-const index (_ BitVec 64))
(declare-const log-width (_ BitVec 2))
(define-fun wide ((word (_ BitVec 64))) (_ BitVec 68)
  ((_ zero_extend 4) word))
(define-fun fits-count () Bool
  (and (bvsge count #x0000000000000000)
       (bvule count (bvlshr #x7ffffffffffffff7 ((_ zero_extend 62) log-width)))))
(define-fun size-exact () (_ BitVec 68)
  (bvadd (wide #x0000000000000008)
         (bvshl (wide count) ((_ zero_extend 66) log-width))))
(define-fun size-native () (_ BitVec 64)
  (bvadd #x0000000000000008
         (bvshl count ((_ zero_extend 62) log-width))))
(define-fun index-end () (_ BitVec 68)
  (bvadd (wide #x0000000000000008)
         (bvshl (bvadd (wide index) (_ bv1 68)) ((_ zero_extend 66) log-width))))
(assert (or
  (not (= fits-count
          (and (bvsge count #x0000000000000000)
               (bvule size-exact (wide #x7fffffffffffffff)))))
  (and fits-count
    (or (not (= (wide size-native) size-exact))
        (and (bvult index count) (bvugt index-end size-exact))))))
(check-sat)
