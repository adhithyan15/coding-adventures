@group(0) @binding(0) var<storage, read> lhs: array<u32>;
@group(0) @binding(1) var<storage, read> rhs: array<u32>;
@group(0) @binding(2) var<storage, read_write> result: array<u32>;

@compute @workgroup_size(64)
fn add_i32(@builtin(global_invocation_id) global: vec3<u32>) {
    let lane = global.x;
    if (lane < arrayLength(&result)) {
        result[lane] = lhs[lane] + rhs[lane];
    }
}
