// Each generator ends up in a cycle through its own frame: the parameter `x`
// refers to an object that refers to the generator. Only what the prologue
// made, `arguments` or a closure in a parameter default, is kept in `held`.
globalThis.held = {};
globalThis.refs = {};

function* syncArguments(x) { held.syncArguments = arguments; x = { deep: { v: 7 } }; x.it = yield; yield }
async function* asyncArguments(x) { held.asyncArguments = arguments; x = { deep: { v: 7 } }; x.it = yield; yield }
function* syncClosure(x, read = () => x, write = value => { x = value }) { held.syncClosure = read; write({ deep: { v: 7 } }); read().it = yield; yield }
async function* asyncClosure(x, read = () => x, write = value => { x = value }) { held.asyncClosure = read; write({ deep: { v: 7 } }); read().it = yield; yield }

for (const make of [syncArguments, asyncArguments, syncClosure, asyncClosure]) {
  const it = make(0);
  refs[make.name] = new WeakRef(it);
  it.next();
  it.next(it);
}

// Never started: `this` refers to the generator, and only the closure in the
// parameter default refers to `this`.
for (const [name, make] of [
  ["syncThis", function* (read = (held.syncThis = () => this)) {}],
  ["asyncThis", async function* (read = (held.asyncThis = () => this)) {}],
]) {
  const self = { deep: { v: 7 } };
  self.it = make.call(self);
  refs[name] = new WeakRef(self.it);
}
