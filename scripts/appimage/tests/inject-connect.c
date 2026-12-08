#include <arpa/inet.h>
#include <netinet/in.h>
#include <sys/socket.h>
#include <unistd.h>

/* A constructor so the connect happens at load, before the host program runs. */
__attribute__((constructor)) static void inject_connect(void)
{
	struct sockaddr_in addr = {
		.sin_family = AF_INET,
		.sin_port = htons(443),
		.sin_addr.s_addr = htonl(0x01010101u),
	};
	int fd = socket(AF_INET, SOCK_STREAM, 0);

	if (fd < 0)
		return;

	(void)connect(fd, (const struct sockaddr *)&addr, sizeof addr);
	close(fd);
}
