package fixture

import "testing"

func TestTagPanic(t *testing.T) {
    trace:=[]string{}
    panicked:=false
    func() {
        defer func() { if value:=recover(); value=="tag" { panicked=true } else if value!=nil { t.Fatalf("panic=%v",value) } }()
        _=Choose(func() Stage { trace=append(trace,"tag"); panic("tag") }, func() Stage { trace=append(trace,"expected"); return 1 })
    }()
    if !panicked || len(trace)!=1 || trace[0]!="tag" { t.Fatalf("panicked=%v trace=%v",panicked,trace) }
}
