//! Heap probe: prepare + count + build the UI view, reporting live heap bytes.
//! Run: cargo run --release -p qcaa-desktop --example memprobe -- <docx>

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

struct Counting;

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let ptr = System.alloc(layout);
        if !ptr.is_null() {
            let live = LIVE.fetch_add(layout.size(), Ordering::Relaxed) + layout.size();
            PEAK.fetch_max(live, Ordering::Relaxed);
        }
        ptr
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
        System.dealloc(ptr, layout);
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let out = System.realloc(ptr, layout, new_size);
        if !out.is_null() {
            if new_size >= layout.size() {
                let live = LIVE.fetch_add(new_size - layout.size(), Ordering::Relaxed) + new_size
                    - layout.size();
                PEAK.fetch_max(live, Ordering::Relaxed);
            } else {
                LIVE.fetch_sub(layout.size() - new_size, Ordering::Relaxed);
            }
        }
        out
    }
}

#[global_allocator]
static ALLOC: Counting = Counting;

fn mb(bytes: usize) -> f64 {
    bytes as f64 / (1024.0 * 1024.0)
}

fn report(label: &str) {
    println!(
        "{label:<28} live {:8.2} MB   peak {:8.2} MB",
        mb(LIVE.load(Ordering::Relaxed)),
        mb(PEAK.load(Ordering::Relaxed))
    );
}

fn main() {
    let path = std::env::args().nth(1).expect("usage: memprobe <docx>");
    let path = std::path::PathBuf::from(path);
    println!(
        "size_of Span {} bytes, DecisionRecord {} bytes",
        std::mem::size_of::<qcaa_core::model::Span>(),
        std::mem::size_of::<qcaa_core::model::DecisionRecord>()
    );
    report("start");

    let mut document = qcaa_core::pipeline::prepare(&path, Default::default()).unwrap();
    report("document prepared");

    let decisions = qcaa_core::pipeline::default_decisions(&document);
    report("decisions");

    let ranges = qcaa_core::citations::citation_ranges(&document);
    report("citation ranges");

    let detail = qcaa_core::pipeline::apply_detailed_with_ranges(&document, &decisions, &ranges);
    report("count detail");

    let view = qcaa_desktop::view::document_view_from_detail(
        &path, &document, &decisions, &detail, false, &ranges,
    );
    report("view built");
    let spans: usize = view.blocks.iter().map(|b| b.spans.len()).sum::<usize>()
        + view
            .tables
            .iter()
            .flat_map(|t| t.rows.iter().flatten())
            .map(|c| c.spans.len())
            .sum::<usize>();
    println!("blocks {} spans {}", view.blocks.len(), spans);
    drop(view);
    report("view dropped");

    // Attribution: drop one part of the model at a time.
    fn each_block_mut(
        document: &mut qcaa_core::model::Document,
        mut f: impl FnMut(&mut qcaa_core::model::Block),
    ) {
        for block in &mut document.blocks {
            f(block);
        }
        for table in &mut document.tables {
            for row in &mut table.rows {
                for cell in row {
                    f(cell);
                }
            }
        }
    }
    each_block_mut(&mut document, |block| {
        for span in &mut block.spans {
            span.base.rule_id = None;
            span.base.reason = None;
        }
    });
    report("minus span rule/reason");
    each_block_mut(&mut document, |block| {
        for span in &mut block.spans {
            span.text = String::new();
        }
    });
    report("minus span text");
    each_block_mut(&mut document, |block| {
        block.raw_text = String::new();
    });
    report("minus block raw_text");
    document.blocks.shrink_to_fit();
    for table in &mut document.tables {
        for row in &mut table.rows {
            row.shrink_to_fit();
            for cell in row.iter_mut() {
                cell.spans.shrink_to_fit();
            }
        }
        table.rows.shrink_to_fit();
    }
    for block in &mut document.blocks {
        block.spans.shrink_to_fit();
    }
    report("after shrink_to_fit");
}
