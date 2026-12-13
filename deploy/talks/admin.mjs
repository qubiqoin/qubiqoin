// Founder factors are provisioned locally. No default password.
import { Store, credential, usernameOf } from './store.mjs';

process.umask(0o077);
const [action, arg] = process.argv.slice(2);
async function input() {
  if (process.stdin.isTTY) throw new Error('Read from a hidden prompt through a pipe.');
  let value = '';
  process.stdin.setEncoding('utf8');
  for await (const chunk of process.stdin) {
    value += chunk;
    if (value.length > 1024) throw new Error('Unexpected input length.');
  }
  return value.replace(/\r?\n$/, '');
}

if (action === 'founder-verifier') {
  const { salt, verifier } = await credential(await input());
  console.log(salt.toString('hex') + ':' + verifier.toString('hex'));
} else {
  const store = new Store('/var/lib/qubiqoin-talks/talks.sqlite');
  try {
    if (action === 'founder-code') {
      console.log(store.founderCode());
    } else if (action === 'activate-founder' || action === 'rotate-founder') {
      const value = await input();
      if (!/^[a-f0-9]{32}:[a-f0-9]{64}$/.test(value)) throw new Error('Invalid founder verifier.');
      const [salt, verifier] = value.split(':').map(part => Buffer.from(part, 'hex'));
      if (action === 'rotate-founder') store.rotateFounder({salt, verifier});
      else store.activateFounder({ salt, verifier });
    } else if (action === 'disable') {
      store.disable(usernameOf(arg));
    } else if (action === 'remove' && Number.isSafeInteger(Number(arg)) && Number(arg) > 0) {
      store.removeMessage(Number(arg));
    } else {
      throw new Error('Use founder-code, activate-founder, rotate-founder, disable USERNAME or remove MESSAGE_ID.');
    }
  } finally { store.close(); }
}
