import { talksServer } from './api.mjs';

process.umask(0o077);
const server = talksServer({ database: '/var/lib/qubiqoin-talks/talks.sqlite' });
server.listen(40921, '127.0.0.1');
for (const signal of ['SIGTERM', 'SIGINT']) process.once(signal, () => server.close());
