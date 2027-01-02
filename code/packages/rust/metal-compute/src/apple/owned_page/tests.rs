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
fn indeterminate_status_keeps_both_allocations_private_and_charged() {
    let device = MetalDevice::new().expect("requires a real Metal device");
    let page_size = MetalPageIngress::page_bytes();
    let mut ingress = MetalPageIngress::new(&device, page_size);
    let id = ingress.import(2, |bytes| bytes.fill(0)).unwrap();
    let slot = ingress.page.as_mut().unwrap();

    // Exercise the production completion classifier without faulting the GPU.
    // These are genuine allocations with no command submitted against them.
    slot.command = CommandUse::Uncertain;
    slot.unsettled_output = Some(device.alloc(4).unwrap());
    assert!(matches!(
        slot.finish_widen(Err(MetalCommandError::CompletionStatus(3))),
        Err(MetalPageError::Command(
            MetalCommandError::CompletionStatus(3)
        ))
    ));
    assert_eq!(slot.command, CommandUse::Uncertain);
    assert!(slot.unsettled_output.is_some());
    assert!(matches!(
        ingress.retire(id),
        Err(MetalPageError::CommandState)
    ));
    assert!(matches!(
        ingress.acknowledge(id),
        Err(MetalPageError::ReleasePending)
    ));
    let before = ingress.snapshot(id).unwrap();
    assert_eq!(before.charged_bytes, page_size);
    assert_eq!((before.callbacks, before.unmap_attempts), (0, 0));
    assert!(matches!(
        ingress.import(2, |_| panic!("uncertain slot reached fill")),
        Err(MetalPageError::SlotOccupied)
    ));
    assert!(matches!(
        ingress.widen(
            &device.command_queue(),
            id,
            PackedWeightFormat::Fp16,
            device.alloc(4).unwrap(),
        ),
        Err(MetalPageError::CommandState)
    ));
    assert_eq!(ingress.snapshot(id).unwrap(), before);
}

#[test]
fn definitive_terminal_error_allows_retirement_then_fresh_widening() {
    let device = MetalDevice::new().expect("requires a real Metal device");
    let mut ingress = MetalPageIngress::new(&device, MetalPageIngress::page_bytes());
    let id = ingress.import(2, |bytes| bytes.fill(0)).unwrap();
    let slot = ingress.page.as_mut().unwrap();
    // This simulates terminal driver status for a staged but unsent command.
    slot.command = CommandUse::Uncertain;
    slot.unsettled_output = Some(device.alloc(4).unwrap());
    assert!(matches!(
        slot.finish_widen(Err(MetalCommandError::CompletionStatus(5))),
        Err(MetalPageError::Command(
            MetalCommandError::CompletionStatus(5)
        ))
    ));
    assert_eq!(slot.command, CommandUse::Failed);
    assert!(slot.unsettled_output.is_none());
    ingress.retire(id).unwrap();
    await_release(&ingress, id);
    ingress.acknowledge(id).unwrap();

    let next = ingress.import(2, |bytes| bytes.fill(0)).unwrap();
    assert!(next > id);
    let output = ingress
        .widen(
            &device.command_queue(),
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
