package hashmapvariantsbench

import (
	"fmt"
	adapter "github.com/adhithyan15/coding-adventures/code/packages/go/hash-map"
	oa "github.com/adhithyan15/coding-adventures/code/packages/go/open-addressing-hash-map"
	chain "github.com/adhithyan15/coding-adventures/code/packages/go/separate-chaining-hash-map"
	"testing"
)

var benchmarkSink int

func BenchmarkMapVariants(b *testing.B) {
	for _, n := range []int{64, 1024} {
		f := newFixture(n)
		if err := checkParity(f); err != nil {
			b.Fatal(err)
		}
		for _, variant := range []string{"adapter", "chaining", "open-addressing"} {
			for _, operation := range []string{"build", "hit", "miss", "overwrite", "delete", "Keys", "Entries"} {
				b.Run(fmt.Sprintf("N=%d/%s/%s", n, operation, variant), func(b *testing.B) {
					switch variant + "/" + operation {
					case "adapter/build":
						b.ReportAllocs()
						b.ResetTimer()
						sum := 0
						for i := 0; i < b.N; i++ {
							m := adapter.New[int]()
							for j, k := range f.keys {
								m.Set(k, j+1)
							}
							sum += m.Size()
						}
						benchmarkSink = sum
					case "adapter/hit":
						m := adapter.New[int]()
						for j, k := range f.keys {
							m.Set(k, j+1)
						}
						b.ReportAllocs()
						b.ResetTimer()
						sum := 0
						for i := 0; i < b.N; i++ {
							for _, k := range f.keys {
								v, ok := m.Get(k)
								if !ok {
									b.Fatal("missing hit")
								}
								sum += v
							}
						}
						benchmarkSink = sum
					case "adapter/miss":
						m := adapter.New[int]()
						for j, k := range f.keys {
							m.Set(k, j+1)
						}
						b.ReportAllocs()
						b.ResetTimer()
						sum := 0
						for i := 0; i < b.N; i++ {
							for _, k := range f.misses {
								_, ok := m.Get(k)
								if ok {
									b.Fatal("unexpected hit")
								}
							}
						}
						benchmarkSink = sum
					case "adapter/overwrite":
						m := adapter.New[int]()
						for j, k := range f.keys {
							m.Set(k, j+1)
						}
						b.ReportAllocs()
						b.ResetTimer()
						sum := 0
						for i := 0; i < b.N; i++ {
							for _, k := range f.keys {
								m.Set(k, i+1)
							}
							sum += m.Size()
						}
						benchmarkSink = sum
					case "adapter/delete":
						b.ReportAllocs()
						b.ResetTimer()
						sum := 0
						for i := 0; i < b.N; i++ {
							b.StopTimer()
							m := adapter.New[int]()
							for j, k := range f.keys {
								m.Set(k, j+1)
							}
							b.StartTimer()
							for _, k := range f.keys {
								if !m.Delete(k) {
									b.Fatal("failed delete")
								}
								sum++
							}
						}
						benchmarkSink = sum
					case "adapter/Keys":
						m := adapter.New[int]()
						for j, k := range f.keys {
							m.Set(k, j+1)
						}
						b.ReportAllocs()
						b.ResetTimer()
						sum := 0
						for i := 0; i < b.N; i++ {
							keys := m.Keys()
							sum += len(keys)
							if len(keys) > 0 {
								sum += int(keys[0][0])
							}
						}
						benchmarkSink = sum
					case "adapter/Entries":
						m := adapter.New[int]()
						for j, k := range f.keys {
							m.Set(k, j+1)
						}
						b.ReportAllocs()
						b.ResetTimer()
						sum := 0
						for i := 0; i < b.N; i++ {
							entries := m.Entries()
							sum += len(entries)
							if len(entries) > 0 {
								sum += entries[0].Value
							}
						}
						benchmarkSink = sum
					case "chaining/build":
						b.ReportAllocs()
						b.ResetTimer()
						sum := 0
						for i := 0; i < b.N; i++ {
							m := chain.New[int]()
							for j, k := range f.keys {
								m.Set(k, j+1)
							}
							sum += m.Size()
						}
						benchmarkSink = sum
					case "chaining/hit":
						m := chain.New[int]()
						for j, k := range f.keys {
							m.Set(k, j+1)
						}
						b.ReportAllocs()
						b.ResetTimer()
						sum := 0
						for i := 0; i < b.N; i++ {
							for _, k := range f.keys {
								v, ok := m.Get(k)
								if !ok {
									b.Fatal("missing hit")
								}
								sum += v
							}
						}
						benchmarkSink = sum
					case "chaining/miss":
						m := chain.New[int]()
						for j, k := range f.keys {
							m.Set(k, j+1)
						}
						b.ReportAllocs()
						b.ResetTimer()
						sum := 0
						for i := 0; i < b.N; i++ {
							for _, k := range f.misses {
								_, ok := m.Get(k)
								if ok {
									b.Fatal("unexpected hit")
								}
							}
						}
						benchmarkSink = sum
					case "chaining/overwrite":
						m := chain.New[int]()
						for j, k := range f.keys {
							m.Set(k, j+1)
						}
						b.ReportAllocs()
						b.ResetTimer()
						sum := 0
						for i := 0; i < b.N; i++ {
							for _, k := range f.keys {
								m.Set(k, i+1)
							}
							sum += m.Size()
						}
						benchmarkSink = sum
					case "chaining/delete":
						b.ReportAllocs()
						b.ResetTimer()
						sum := 0
						for i := 0; i < b.N; i++ {
							b.StopTimer()
							m := chain.New[int]()
							for j, k := range f.keys {
								m.Set(k, j+1)
							}
							b.StartTimer()
							for _, k := range f.keys {
								if !m.Delete(k) {
									b.Fatal("failed delete")
								}
								sum++
							}
						}
						benchmarkSink = sum
					case "chaining/Keys":
						m := chain.New[int]()
						for j, k := range f.keys {
							m.Set(k, j+1)
						}
						b.ReportAllocs()
						b.ResetTimer()
						sum := 0
						for i := 0; i < b.N; i++ {
							keys := m.Keys()
							sum += len(keys)
							if len(keys) > 0 {
								sum += int(keys[0][0])
							}
						}
						benchmarkSink = sum
					case "chaining/Entries":
						m := chain.New[int]()
						for j, k := range f.keys {
							m.Set(k, j+1)
						}
						b.ReportAllocs()
						b.ResetTimer()
						sum := 0
						for i := 0; i < b.N; i++ {
							entries := m.Entries()
							sum += len(entries)
							if len(entries) > 0 {
								sum += entries[0].Value
							}
						}
						benchmarkSink = sum
					case "open-addressing/build":
						b.ReportAllocs()
						b.ResetTimer()
						sum := 0
						for i := 0; i < b.N; i++ {
							m := oa.New[int]()
							for j, k := range f.keys {
								if err := m.Set(k, j+1); err != nil {
									b.Fatal(err)
								}
							}
							sum += m.Size()
						}
						benchmarkSink = sum
					case "open-addressing/hit":
						m := oa.New[int]()
						for j, k := range f.keys {
							if err := m.Set(k, j+1); err != nil {
								b.Fatal(err)
							}
						}
						b.ReportAllocs()
						b.ResetTimer()
						sum := 0
						for i := 0; i < b.N; i++ {
							for _, k := range f.keys {
								v, ok := m.Get(k)
								if !ok {
									b.Fatal("missing hit")
								}
								sum += v
							}
						}
						benchmarkSink = sum
					case "open-addressing/miss":
						m := oa.New[int]()
						for j, k := range f.keys {
							if err := m.Set(k, j+1); err != nil {
								b.Fatal(err)
							}
						}
						b.ReportAllocs()
						b.ResetTimer()
						sum := 0
						for i := 0; i < b.N; i++ {
							for _, k := range f.misses {
								_, ok := m.Get(k)
								if ok {
									b.Fatal("unexpected hit")
								}
							}
						}
						benchmarkSink = sum
					case "open-addressing/overwrite":
						m := oa.New[int]()
						for j, k := range f.keys {
							if err := m.Set(k, j+1); err != nil {
								b.Fatal(err)
							}
						}
						b.ReportAllocs()
						b.ResetTimer()
						sum := 0
						for i := 0; i < b.N; i++ {
							for _, k := range f.keys {
								if err := m.Set(k, i+1); err != nil {
									b.Fatal(err)
								}
							}
							sum += m.Size()
						}
						benchmarkSink = sum
					case "open-addressing/delete":
						b.ReportAllocs()
						b.ResetTimer()
						sum := 0
						for i := 0; i < b.N; i++ {
							b.StopTimer()
							m := oa.New[int]()
							for j, k := range f.keys {
								if err := m.Set(k, j+1); err != nil {
									b.Fatal(err)
								}
							}
							b.StartTimer()
							for _, k := range f.keys {
								if !m.Delete(k) {
									b.Fatal("failed delete")
								}
								sum++
							}
						}
						benchmarkSink = sum
					case "open-addressing/Keys":
						m := oa.New[int]()
						for j, k := range f.keys {
							if err := m.Set(k, j+1); err != nil {
								b.Fatal(err)
							}
						}
						b.ReportAllocs()
						b.ResetTimer()
						sum := 0
						for i := 0; i < b.N; i++ {
							keys := m.Keys()
							sum += len(keys)
							if len(keys) > 0 {
								sum += int(keys[0][0])
							}
						}
						benchmarkSink = sum
					case "open-addressing/Entries":
						m := oa.New[int]()
						for j, k := range f.keys {
							if err := m.Set(k, j+1); err != nil {
								b.Fatal(err)
							}
						}
						b.ReportAllocs()
						b.ResetTimer()
						sum := 0
						for i := 0; i < b.N; i++ {
							entries := m.Entries()
							sum += len(entries)
							if len(entries) > 0 {
								sum += entries[0].Value
							}
						}
						benchmarkSink = sum
					}
				})
			}
		}
	}
}
