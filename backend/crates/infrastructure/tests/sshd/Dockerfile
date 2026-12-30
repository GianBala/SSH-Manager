# Servidor SSH descartável, usado só pelos testes. Não use em produção.
FROM alpine:3.23
RUN apk add --no-cache openssh-server openssh-sftp-server openssh-server-pam bash vim ncurses procps coreutils \
 && adduser -D -s /bin/bash teste && echo 'teste:senha-de-teste' | chpasswd \
 && mkdir -p /home/teste/.ssh && chmod 700 /home/teste/.ssh && chown teste:teste /home/teste/.ssh \
 && ssh-keygen -q -t ed25519 -N '' -f /etc/ssh/ssh_host_ed25519_key \
 && ssh-keygen -q -t rsa -b 3072 -N '' -f /etc/ssh/ssh_host_rsa_key
RUN printf '%s\n' 'PasswordAuthentication yes' 'KbdInteractiveAuthentication no' 'PermitRootLogin no' 'AllowTcpForwarding yes' 'Subsystem sftp /usr/lib/ssh/sftp-server' > /etc/ssh/sshd_config
EXPOSE 22
CMD ["/usr/sbin/sshd", "-D", "-e"]
