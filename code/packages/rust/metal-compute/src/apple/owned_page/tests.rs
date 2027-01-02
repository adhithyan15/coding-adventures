use super::*;
use objc_bridge::{retain, NIL};
use std::time::{Duration, Instant};

fn await_release(ingress: &MetalPageIngress<'_>, generation: u64) -> MetalPageSnapshot {
    let end = Instant::now() + Duration::from_secs(3);
    loop {
        let snapshot = ingress.snapshot(generation).unwrap();
        if snapshot.release == MetalPageRelease::Released {
            return snapshot;
        }
        assert!(Instant::now() < end, "{snapshot:?}");
        std::thread::yield_now();
    }
}

#[test]
fn native_retention_keeps_an_acknowledged_command_page_charged_until_deallocation() {
    let device = MetalDevice::new().expect("requires a real Metal device");
    let queue = device.command_queue();
    let page_size = MetalPageIngress::page_bytes();
    let mut ingress = MetalPageIngress::new(&device, page_size);
    let id = ingress
        .import(2, |bytes| bytes.copy_from_slice(&[0, 0x3c]))
        .unwrap();
    let buffer = ingress
        .page
        .as_ref()
        .unwrap()
        .buffer
        .as_ref()
        .unwrap()
        .buffer;
    // Inspect the fresh page before GPU work. The public fill saw only the
    // packed prefix, and the initial VM zero fill covered its unused tail.
    let contents = unsafe { msg_ptr!(buffer, "contents") };
    let page = unsafe { slice::from_raw_parts(contents.cast::<u8>(), page_size) };
    assert_eq!(&page[..2], &[0, 0x3c]);
    assert!(page[2..].iter().all(|&byte| byte == 0));

    // Hold a genuine separate Objective-C reference across command completion.
    let extra = AutoRelease(unsafe { retain(buffer) });
    let output = ingress
        .widen(
            &queue,
            id,
            PackedWeightFormat::Fp16,
            device.alloc(4).unwrap(),
        )
        .unwrap();
    assert_eq!(output.as_slice(), &1.0_f32.to_le_bytes());

    let pending = ingress.retire(id).unwrap();
    assert_eq!(pending.release, MetalPageRelease::Pending);
    assert_eq!(
        (
            pending.charged_bytes,
            pending.callbacks,
            pending.unmap_attempts
        ),
        (page_size, 0, 0)
    );
    assert_eq!(ingress.retire(id).unwrap(), pending);
    assert!(matches!(
        ingress.acknowledge(id),
        Err(MetalPageError::ReleasePending)
    ));
    assert!(matches!(
        ingress.import(2, |_| panic!("occupied slot reached fill")),
        Err(MetalPageError::SlotOccupied)
    ));

    drop(extra);
    let released = await_release(&ingress, id);
    assert_eq!(
        (
            released.charged_bytes,
            released.callbacks,
            released.unmap_attempts
        ),
        (0, 1, 1)
    );
    ingress.acknowledge(id).unwrap();
    let next = ingress.import(2, |bytes| bytes.fill(0)).unwrap();
    assert!(next > id);
    assert!(matches!(
        ingress.retire(id),
        Err(MetalPageError::StaleGeneration)
    ));
    ingress.retire(next).unwrap();
    await_release(&ingress, next);
    ingress.acknowledge(next).unwrap();
}

#[test]
fn nil_constructor_reclaims_unwrapped_vm_without_a_native_callback_and_allows_retry() {
    let device = MetalDevice::new().expect("requires a real Metal device");
    let mut ingress = MetalPageIngress::new(&device, MetalPageIngress::page_bytes());
    let mut refused_owner = None;
    let result = ingress.import_with(
        2,
        |bytes| bytes.fill(0),
        |_, record| {
            refused_owner = Some(AutoRelease(unsafe { retain(record) }));
            NIL
        },
    );
    assert!(matches!(result, Err(MetalPageError::ImportRefused)));
    assert!(ingress.page.is_none());
    let owner = refused_owner.unwrap();
    let mut refused = NativeStatus::default();
    unsafe { nv_owned_page_snapshot(owner.0, &mut refused) };
    assert_eq!(
        (refused.callbacks, refused.unmap_attempts, refused.released),
        (0, 1, 1)
    );

    let retry = ingress.import(2, |bytes| bytes.fill(0)).unwrap();
    ingress.retire(retry).unwrap();
    await_release(&ingress, retry);
    ingress.acknowledge(retry).unwrap();
}

#[test]
fn pending_observations_return_the_same_native_destination_once() {
    let device = MetalDevice::new().expect("requires a real Metal device");
    let queue = device.command_queue();
    let page_size = MetalPageIngress::page_bytes();
    let mut ingress = MetalPageIngress::new(&device, page_size);
    let id = ingress
        .import(2, |bytes| bytes.copy_from_slice(&[0, 0x3c]))
        .unwrap();
    let destination = device.alloc(4).unwrap();
    let original = destination.buffer;
    let mut submitted = None;
    assert!(matches!(
        ingress.widen_with(
            &queue,
            id,
            PackedWeightFormat::Fp16,
            destination,
            |command| {
                // Complete genuine GPU work, then mask its first observation.
                assert_eq!(command.wait_status(), SubmittedMetalCommand::COMPLETED);
                submitted = Some(command.buffer.0);
                3
            }
        ),
        Err(MetalPageError::Command(
            MetalCommandError::CompletionStatus(3)
        ))
    ));
    let CommandUse::Pending(pending) = &ingress.page.as_ref().unwrap().command else {
        panic!("unconfirmed submission lost its owner");
    };
    assert_eq!(pending.command.buffer.0, submitted.unwrap());
    assert_eq!(pending.output.buffer, original);
    assert_eq!(pending._queue.0, queue.queue);

    let before = ingress.snapshot(id).unwrap();
    assert_eq!(before.charged_bytes, page_size);
    assert_eq!((before.callbacks, before.unmap_attempts), (0, 0));
    assert!(matches!(
        ingress.retire(id),
        Err(MetalPageError::CommandState)
    ));
    assert!(matches!(
        ingress.acknowledge(id),
        Err(MetalPageError::ReleasePending)
    ));
    assert!(matches!(
        ingress.import(2, |_| panic!("pending slot reached fill")),
        Err(MetalPageError::SlotOccupied)
    ));
    assert!(matches!(
        ingress.widen(
            &queue,
            id,
            PackedWeightFormat::Fp16,
            device.alloc(4).unwrap()
        ),
        Err(MetalPageError::CommandState)
    ));
    for raw in [0, 1, 2, 3, u64::MAX] {
        let poll = ingress.poll_widen_with(id, |command| {
            assert_eq!(command.buffer.0, submitted.unwrap());
            raw
        });
        assert!(
            matches!(poll, Ok(MetalPagePoll::Pending { native_status }) if native_status == raw)
        );
        assert_eq!(ingress.snapshot(id).unwrap(), before);
    }
    assert!(matches!(
        ingress.poll_widen_with(id + 1, |_| panic!("stale poll reached the command")),
        Err(MetalPageError::StaleGeneration)
    ));

    // Queue ownership survives the end of the caller's native queue handle.
    drop(queue);
    let destination = match ingress.poll_widen(id) {
        Ok(MetalPagePoll::Ready(output)) => output,
        _ => panic!("completed Metal command did not release the destination"),
    };
    assert_eq!(destination.buffer, original);
    assert_eq!(destination.as_slice(), &1.0_f32.to_le_bytes());
    assert!(matches!(
        ingress.poll_widen_with(id, |_| panic!("duplicate poll reached the command")),
        Err(MetalPageError::CommandState)
    ));
    ingress.retire(id).unwrap();
    await_release(&ingress, id);
    ingress.acknowledge(id).unwrap();
}

#[test]
fn pending_to_terminal_error_discards_output_and_retires_for_a_fresh_widening() {
    let device = MetalDevice::new().expect("requires a real Metal device");
    let queue = device.command_queue();
    let mut ingress = MetalPageIngress::new(&device, MetalPageIngress::page_bytes());
    let id = ingress.import(2, |bytes| bytes.fill(0)).unwrap();
    let mut submitted = None;
    assert!(matches!(
        ingress.widen_with(
            &queue,
            id,
            PackedWeightFormat::Fp16,
            device.alloc(4).unwrap(),
            |command| {
                assert_eq!(command.wait_status(), SubmittedMetalCommand::COMPLETED);
                submitted = Some(command.buffer.0);
                3
            },
        ),
        Err(MetalPageError::Command(
            MetalCommandError::CompletionStatus(3)
        ))
    ));
    let observed = ingress.poll_widen_with(id, |command| {
        // Fault only the observation of completed work. Do not fault the device.
        assert_eq!(command.buffer.0, submitted.unwrap());
        5
    });
    assert!(matches!(
        observed,
        Err(MetalPageError::Command(
            MetalCommandError::CompletionStatus(5)
        ))
    ));
    assert!(matches!(
        ingress.page.as_ref().unwrap().command,
        CommandUse::Failed
    ));
    assert!(matches!(
        ingress.poll_widen_with(id, |_| panic!("duplicate failure reached the command")),
        Err(MetalPageError::CommandState)
    ));

    ingress.retire(id).unwrap();
    let released = await_release(&ingress, id);
    assert_eq!(
        (
            released.callbacks,
            released.unmap_attempts,
            released.charged_bytes
        ),
        (1, 1, 0)
    );
    ingress.acknowledge(id).unwrap();

    let next = ingress.import(2, |bytes| bytes.fill(0)).unwrap();
    assert!(next > id);
    assert!(matches!(
        ingress.poll_widen(id),
        Err(MetalPageError::StaleGeneration)
    ));
    let output = ingress
        .widen(
            &queue,
            next,
            PackedWeightFormat::Fp16,
            device.alloc(4).unwrap(),
        )
        .unwrap();
    assert_eq!(output.as_slice(), &0_u32.to_le_bytes());
    ingress.retire(next).unwrap();
    await_release(&ingress, next);
    ingress.acknowledge(next).unwrap();
}
