obj-m += bc250_pm.o
KDIR ?= /lib/modules/$(shell uname -r)/build
LLVM_FLAG := $(if $(shell grep -s '^CONFIG_CC_IS_CLANG=y' $(KDIR)/.config),LLVM=1)

ifneq ($(srctree),)
SYSCORE_H := $(srctree)/include/linux/syscore_ops.h
ifneq ($(wildcard $(SYSCORE_H)),)
HAS_SYSCORE_CTX := $(shell grep -qs 'struct syscore {' $(SYSCORE_H) && echo 1 || echo 0)
ccflags-y += -DBC250_PM_SYSCORE_CTX=$(HAS_SYSCORE_CTX)
endif
endif

all:
	$(MAKE) -C $(KDIR) M=$(CURDIR) $(LLVM_FLAG) modules

clean:
	$(MAKE) -C $(KDIR) M=$(CURDIR) $(LLVM_FLAG) clean
