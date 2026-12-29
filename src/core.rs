use anyhow::Result;
use std::sync::LazyLock;
use wasmi::{Engine, Linker, Module, Store, WasmParams, WasmResults};

pub fn decide<A: WasmParams, R: WasmResults>(name: &str, args: A) -> Result<R> {
    static MODULE: LazyLock<Module> = LazyLock::new(|| {
        Module::new(
            &Engine::default(),
            include_bytes!("../appcore/app.wasm").as_slice(),
        )
        .expect("invalid embedded Blood module")
    });
    let engine = MODULE.engine();
    let mut store = Store::new(engine, ());
    let instance = Linker::new(engine)
        .instantiate(&mut store, &MODULE)?
        .start(&mut store)?;
    Ok(instance
        .get_typed_func::<A, R>(&store, name)?
        .call(&mut store, args)?)
}
