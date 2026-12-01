package mcrs.capture.mixin;

import com.mojang.blaze3d.platform.Window;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

@Mixin(Window.class)
abstract class WindowMixin {
	@Inject(method = "show", at = @At("HEAD"), cancellable = true)
	private void mcrs$keepHidden(CallbackInfo ci) {
		ci.cancel();
	}
}
