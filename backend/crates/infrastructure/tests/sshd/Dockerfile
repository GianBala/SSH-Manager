# Servidores SSH descartáveis, usados só pelos testes. Não use em produção.
FROM alpine:3.23
RUN apk add --no-cache openssh-server openssh-sftp-server openssh-server-pam bash vim ncurses procps coreutils \
 && adduser -D -s /bin/bash teste && echo 'teste:senha-de-teste' | chpasswd \
 && mkdir -p /home/teste/.ssh && chmod 700 /home/teste/.ssh && chown teste:teste /home/teste/.ssh \
 && ssh-keygen -q -t ed25519 -N '' -f /etc/ssh/ssh_host_ed25519_key \
 && ssh-keygen -q -t rsa -b 3072 -N '' -f /etc/ssh/ssh_host_rsa_key
# Os testes erram senhas de propósito e em paralelo; sem punição, um não derruba o outro.
RUN printf '%s\n' 'PasswordAuthentication yes' 'AuthorizedKeysFile .ssh/authorized_keys .ssh/limitadas' 'KbdInteractiveAuthentication no' 'PermitRootLogin no' 'AllowTcpForwarding yes' 'PerSourcePenalties no' 'MaxStartups 100:30:200' 'Subsystem sftp /usr/lib/ssh/sftp-server' > /etc/ssh/sshd_config
COPY servidores.sh /servidores.sh
EXPOSE 22 2201 2202 2203 2204 2205 2206 2207 2208 2209
CMD ["sh", "/servidores.sh"]
