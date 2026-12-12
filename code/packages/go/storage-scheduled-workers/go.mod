module github.com/adhithyan15/coding-adventures/code/packages/go/storage-scheduled-workers

go 1.26

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-schedule-replay v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-schedule-state v0.0.0
)

replace (
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-schedule-replay => ../storage-schedule-replay
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-schedule-state => ../storage-schedule-state
)
