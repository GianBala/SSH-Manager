# Um servidor comum na porta 22 e variações nas demais.
sshd=/usr/sbin/sshd
# Restrito: recusa qualquer canal além do terminal.
$sshd -p 2201 -o MaxSessions=1
# Só troca de chaves pós-quântica e só clássica.
$sshd -p 2202 -o KexAlgorithms=mlkem768x25519-sha256
$sshd -p 2203 -o KexAlgorithms=curve25519-sha256
# Senha só por desafio interativo, e chave seguida de desafio (dois fatores).
pam="$sshd.pam -o UsePAM=yes -o PasswordAuthentication=no -o KbdInteractiveAuthentication=yes"
$pam -p 2204
$pam -p 2205 -o AuthenticationMethods=publickey,keyboard-interactive
# Quem alcança as portas pedidas pelo cliente: a rede, quem o cliente disser, ninguém, e um que não
# deixa conferir.
$sshd -p 2206 -o GatewayPorts=yes
$sshd -p 2207 -o GatewayPorts=clientspecified
$sshd -p 2208 -o AllowTcpForwarding=local
$sshd -p 2209 -o AllowTcpForwarding=remote
exec $sshd -D -e -p 22
