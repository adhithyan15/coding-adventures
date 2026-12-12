module github.com/adhithyan15/coding-adventures/code/packages/go/nvme-queue-pair

go 1.26.1

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/nvme-completion-ring v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/nvme-submission-ring v0.0.0
)

replace github.com/adhithyan15/coding-adventures/code/packages/go/nvme-completion-ring => ../nvme-completion-ring

replace github.com/adhithyan15/coding-adventures/code/packages/go/nvme-submission-ring => ../nvme-submission-ring
